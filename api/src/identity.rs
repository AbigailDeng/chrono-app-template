use super::*;
use crate::auth_policy as policy;
use crate::replay::ReplayGuard;
use crate::replay_bridge::ReplayScope;
use chrono_app_runtime::refresh::{OnDemandRefresh, RefreshTradeoff};
use jsonwebtoken::{decode, decode_header, jwk::JwkSet, Algorithm, DecodingKey, Validation};
use mongodb::bson::doc;
use url::Url;
pub const BAD: ApiError = ApiError(StatusCode::UNAUTHORIZED, "invalid_identity");
pub const DOWN: ApiError = ApiError(StatusCode::SERVICE_UNAVAILABLE, "identity_unavailable");
pub const LOCAL_CLUSTER: bool = cfg!(all(feature = "local-cluster", debug_assertions));

pub fn client(a: &App, issuer: &str, jwks: &Url) -> Result<nyxid_client::Builder> {
    let profile = a.org_base.join("/oauth/userinfo").map_err(|_| DOWN)?;
    Ok(nyxid_client::NyxId::builder(issuer)
        .issuers([issuer])
        .audiences([issuer])
        .endpoint(nyxid_client::Endpoint::PublicKeys, jwks.as_str())
        .endpoint(nyxid_client::Endpoint::UserInfo, profile.as_str())
        .question_timeout(Duration::from_secs(8))
        .key_cache_lifetime(Duration::from_secs(300))
        .transport(Transport(a.http.clone())))
}

#[derive(Clone)]
pub(crate) struct Transport(pub reqwest::Client);

#[derive(Clone)]
struct ReadContext {
    request_id: Option<String>,
    subscriber: summer::tracing::Dispatch,
}

impl nyxid_client::Transport for Transport {
    fn key_request_context(&self) -> axum::http::Extensions {
        let mut context = axum::http::Extensions::new();
        context.insert(ReadContext {
            request_id: crate::http_request_id().try_with(Clone::clone).ok(),
            subscriber: summer::tracing::dispatcher::get_default(Clone::clone),
        });
        context
    }

    fn send(
        &self,
        mut request: axum::http::Request<Vec<u8>>,
        limit: usize,
    ) -> nyxid_client::ResponseFuture<'_> {
        use summer::tracing::instrument::WithSubscriber;
        let context = request.extensions_mut().remove::<ReadContext>();
        let operation = match request.uri().path() {
            _ if context.is_some() => "jwks",
            "/oauth/userinfo" => "userinfo",
            "/api/v1/users/me/authorization" => "authorization",
            "/api/v1/users/me" => "profile",
            "/api/v1/orgs" => "orgs",
            path if path.starts_with("/api/v1/admin/service-accounts/") => "service_account",
            path if path.contains("/members/") => "membership",
            path if path.starts_with("/api/v1/orgs/") => "org_role",
            "/api/v1/keys" => "keys",
            path if path.starts_with("/api/v1/catalog/") => "catalog",
            _ => "discovery",
        };
        let run = move |id| async move {
            let request =
                reqwest::Request::try_from(request).map_err(|_| nyxid_client::NoAnswer::Lost)?;
            self.request(request, limit, operation, id).await
        };
        match context {
            Some(c) => Box::pin(run(c.request_id).with_subscriber(c.subscriber)),
            None => Box::pin(run(crate::http_request_id().try_with(Clone::clone).ok())),
        }
    }
}

impl Transport {
    async fn request(
        &self,
        request: reqwest::Request,
        limit: usize,
        operation: &'static str,
        request_id: Option<String>,
    ) -> std::result::Result<axum::http::Response<Vec<u8>>, nyxid_client::NoAnswer> {
        use nyxid_client::NoAnswer;
        use tokio::time::{timeout_at, Instant};
        let start = Instant::now();
        let deadline = start + Duration::from_secs(8);
        let get = request.method() == reqwest::Method::GET;
        let mut attempt = 1;
        let mut request = request;
        loop {
            let first_get = get && attempt == 1;
            let until = if first_get {
                start + Duration::from_secs(4)
            } else {
                deadline
            };
            let backup = first_get.then(|| request.try_clone()).flatten();
            let result = timeout_at(until, self.0.execute(request)).await;
            let retry = get
                && policy::retry_identity_get(attempt, result.is_err(), Instant::now() < deadline);
            let record = |outcome: &'static str, http_status: Option<u16>| {
                if get {
                    summer::tracing::info!(
                        event = "identity_read",
                        request_id,
                        operation,
                        attempt,
                        outcome,
                        retry,
                        http_status,
                        duration_ms = start.elapsed().as_millis() as u64
                    );
                }
            };
            let mut reply = match result {
                Err(_) => {
                    record("header_timeout", None);
                    if retry {
                        request = backup.ok_or(NoAnswer::Lost)?;
                        attempt = 2;
                        continue;
                    }
                    return Err(NoAnswer::Lost);
                }
                Ok(Err(e)) => {
                    record(
                        if e.is_timeout() {
                            "timeout"
                        } else if e.is_connect() {
                            "connect"
                        } else {
                            "transport"
                        },
                        None,
                    );
                    return Err(NoAnswer::Lost);
                }
                Ok(Ok(reply)) => reply,
            };
            let status = reply.status();
            let mut response = axum::http::Response::new(Vec::new());
            *response.status_mut() = status;
            *response.headers_mut() = reply.headers().clone();
            if !status.is_success() {
                record("response", Some(status.as_u16()));
                return Ok(response);
            }
            loop {
                match timeout_at(deadline, reply.chunk()).await {
                    Ok(Ok(Some(chunk))) if chunk.len() <= limit - response.body().len() => {
                        response.body_mut().extend_from_slice(&chunk)
                    }
                    Ok(Ok(Some(_))) => {
                        record("body_decode", Some(status.as_u16()));
                        return Err(NoAnswer::Status(status));
                    }
                    Ok(Ok(None)) => break,
                    failure => {
                        let timeout =
                            failure.is_err() || matches!(failure, Ok(Err(e)) if e.is_timeout());
                        record(
                            if timeout {
                                "body_timeout"
                            } else {
                                "body_transport"
                            },
                            Some(status.as_u16()),
                        );
                        return Err(NoAnswer::Lost);
                    }
                }
            }
            if get && serde_json::from_slice::<serde::de::IgnoredAny>(response.body()).is_err() {
                record("body_decode", Some(status.as_u16()));
            } else if attempt > 1 {
                record("response", Some(status.as_u16()));
            }
            return Ok(response);
        }
    }
}

// verus-boundary 9aafcd70650fa3caed4052ba0c243724dcfbe43510c05a5cbedeb5ebf7d62ec4 Reads the current JWT timestamp from the jsonwebtoken library.
pub fn now() -> u64 {
    jsonwebtoken::get_current_timestamp()
}
// verus-boundary 7027ebbd52b2841e3b21c05fcfc9d7eacee74767eabfb63e3471f56f974de799 Parses a URL, normalizes scheme, loopback and URL components, and enforces trusted_endpoint before returning it.
pub fn endpoint(raw: &str, local: bool) -> std::result::Result<Url, Box<dyn Error>> {
    let u = Url::parse(raw)?;
    let loopback = matches!(u.host_str(), Some("localhost" | "127.0.0.1" | "[::1]"));
    if !policy::trusted_endpoint(
        u.scheme() == "https",
        u.scheme() == "http",
        local,
        loopback,
        !u.username().is_empty() || u.password().is_some(),
        (u.query().is_some(), u.fragment().is_some()),
        raw.trim() == raw,
    ) {
        return Err("invalid trusted endpoint".into());
    }
    Ok(u)
}
// verus-boundary fed3e0960e10f54fd9eab1126b113ebccae7de88b2ceba67bffac7f6498377fd Supplies the multimap’s first entry and duplicate observation to optional_header before decoding the selected value as HTTP text.
pub fn one<'a>(h: &'a HeaderMap, k: &str) -> Result<Option<&'a str>> {
    let mut values = h.get_all(k).iter();
    let first = values.next();
    policy::optional_header(first, values.next().is_some())
        .ok_or(BAD)?
        .map(|v| v.to_str().map_err(|_| BAD))
        .transpose()
}
// verus-boundary d42e6356be96babca6145a75d00a75ae8836857000852eb71f0d7e45fa91072e Uses Rust's Unicode tables for whitespace/control classification and applies identifier to that result and the UTF-8 byte length.
pub fn ident(s: &str) -> bool {
    policy::identifier(
        s.len(),
        s.chars().any(|c| c.is_control() || c.is_whitespace()),
    )
}

pub struct Keys(OnDemandRefresh<JwkSet>);

enum Check<'a> {
    Token {
        issuer: &'a str,
        audience: &'a str,
        proxy: bool,
    },
    Id(&'a nyxid_client::Expected<'a>),
}
impl Keys {
    // verus-boundary 3e190fc364196c982bbe62ffcaf752b7e6abc657ab2fac4f4190c3fa4a8b2294 Creates a JWKS cache with an explicit fail-closed refresh strategy.
    pub fn new() -> Self {
        Self(OnDemandRefresh::new(RefreshTradeoff::RejectExpired))
    }

    // verus-boundary 851bcf625da76906f2be2e55bb4c91258ca4d6a65f5d9ba6393cca949ddbee8d Supplies key presence and monotonic elapsed seconds to refresh_jwks and jwks_retry_ready and maps cooldown to the existing HTTP 503 response.
    async fn key_set(
        &self,
        kid: Option<&str>,
        fetch: impl std::future::Future<Output = Result<JwkSet>>,
    ) -> Result<Arc<JwkSet>> {
        self.0
            .get_or_refresh(
                |set, age| {
                    let missing = kid.is_some_and(|id| set.find(id).is_none());
                    !policy::refresh_jwks(age.as_secs(), missing)
                },
                |last| policy::jwks_retry_ready(last.map(|age| age.as_secs())),
                fetch,
                DOWN,
            )
            .await
    }

    // verus-boundary 253357b84b07fa60898fc15b332cf666fcfdef7d0aba41a02d11b8e1ff321506 Forwards proxy and access-token verification to the shared key selection with their original validation mode.
    pub async fn claims(
        &self,
        http: &reqwest::Client,
        uri: &Url,
        issuer: &str,
        audience: &str,
        token: &str,
        proxy: bool,
    ) -> Result<Value> {
        let check = Check::Token {
            issuer,
            audience,
            proxy,
        };
        self.verified_claims(http, uri, token, check).await
    }

    // verus-boundary 305fa6e401dfe7b18d6d83c32ed58acf4ff3437ac06eb92565e08958357fa1b9 Supplies the browser's exact issuer, audience, nonce and access token to the shared authenticated-claims reader.
    pub async fn id_claims(
        &self,
        http: &reqwest::Client,
        uri: &Url,
        token: &str,
        expected: &nyxid_client::Expected<'_>,
    ) -> Result<Value> {
        self.verified_claims(http, uri, token, Check::Id(expected))
            .await
    }

    // verus-boundary a55df4f627babcde05603de32efd4af9a5506ec5b8bfdc50a82e5902f81423d0 Retains jwt_header, the existing JWKS refresh contract and unique matching_key selection; lets token_check choose the verifier, and returns the refusal of the chosen one without trying the other.
    async fn verified_claims(
        &self,
        http: &reqwest::Client,
        uri: &Url,
        token: &str,
        check: Check<'_>,
    ) -> Result<Value> {
        let (issuer, audience, proxy, expected) = match check {
            Check::Token {
                issuer,
                audience,
                proxy,
            } => (issuer, audience, proxy, None),
            Check::Id(expected) => (
                *expected.issuers.first().ok_or(BAD)?,
                expected.client_id,
                false,
                Some(expected),
            ),
        };
        let header = decode_header(token).map_err(|_| BAD)?;
        let kid = header.kid.as_deref();
        if !policy::jwt_header(
            header.alg == Algorithm::RS256,
            proxy,
            header.typ.as_deref() == Some("JWT"),
            kid.map(ident),
        ) {
            return Err(BAD);
        }
        let keys = self
            .key_set(kid, async {
                use nyxid_client::Transport as _;
                let transport = Transport(http.clone());
                let mut req = axum::http::Request::get(uri.as_str()).body(vec![]).unwrap();
                *req.extensions_mut() = transport.key_request_context();
                let body = transport.send(req, 1024 * 1024).await.map_err(|_| DOWN)?;
                serde_json::from_slice(body.body()).map_err(|_| DOWN)
            })
            .await?;
        let mut matching = keys.keys.iter().filter(|k| {
            policy::matching_key(
                kid.map(|v| k.common.key_id.as_deref() == Some(v)),
                k.common
                    .public_key_use
                    .as_ref()
                    .map(|usage| *usage == jsonwebtoken::jwk::PublicKeyUse::Signature),
                k.common
                    .key_algorithm
                    .map(|a| a == jsonwebtoken::jwk::KeyAlgorithm::RS256),
            )
        });
        let selected = matching.next().ok_or(BAD)?;
        if matching.next().is_some() {
            return Err(BAD);
        }
        let check = policy::token_check(
            expected.is_some(),
            kid.is_some(),
            header.typ.as_deref().map(|kind| kind == "JWT"),
        );
        if let policy::TokenCheck::Library = check {
            let expected = expected.ok_or(BAD)?;
            let document = serde_json::to_vec(&JwkSet {
                keys: vec![selected.clone()],
            })
            .map_err(|_| BAD)?;
            let keys = nyxid_client::Jwks::from_json(&document).ok_or(BAD)?;
            nyxid_client::verify_id_token(token, &keys, expected).map_err(|_| BAD)?;
            use base64::Engine;
            let payload = base64::engine::general_purpose::URL_SAFE_NO_PAD
                .decode(token.split('.').nth(1).ok_or(BAD)?)
                .map_err(|_| BAD)?;
            return serde_json::from_slice(&payload).map_err(|_| BAD);
        }
        let key = DecodingKey::from_jwk(selected).map_err(|_| BAD)?;
        let mut v = Validation::new(Algorithm::RS256);
        v.set_issuer(&[issuer]);
        v.set_audience(&[audience]);
        v.validate_nbf = true;
        v.leeway = 5;
        v.set_required_spec_claims(&["iss", "sub", "aud", "exp"]);
        Ok(decode::<Value>(token, &key, &v).map_err(|_| BAD)?.claims)
    }
}
struct Proxy {
    issuer: String,
    jwks: Url,
    audience: String,
    services: HashMap<String, ReplayScope>,
    replay: ReplayGuard,
}

pub struct Verifier {
    proxy: Option<Proxy>,
    keys: Keys,
}
impl Verifier {
    // verus-boundary 33359b2e6c738638430c4886dc0fbf9f68b1ccb63ba9bb45c5024a3c258b96ed Reads the initialization state of the optional proxy service registry.
    pub fn configured(&self) -> bool {
        self.proxy.is_some()
    }

    // verus-boundary 2ab53f508812e7c8373ac6af5143c723a4bc44f91ef7c5f685aed1b30cf5aaf0 Loads environment settings, validates trusted endpoints and identifiers, and opens the shared collection for distinct service scopes.
    pub fn new(
        env: &Settings,
        store: &store::Store,
        agent_service: Option<&catalog::AgentService>,
    ) -> std::result::Result<Self, Box<dyn Error>> {
        let names = [
            "NYXID_JWT_ISSUER",
            "NYXID_JWKS_URL",
            "NYXID_JWT_AUDIENCE",
            "NYXID_SERVICE_ID",
        ];
        let additional = env.get("NYXID_ADDITIONAL_SERVICE_IDS");
        let proxy = if additional.is_some() || names.iter().any(|n| env.contains_key(*n)) {
            let [issuer, url, aud, svc] =
                names.map(|n| env.get(n).map(String::as_str).unwrap_or(""));
            endpoint(issuer, LOCAL_CLUSTER)?;
            if aud.trim().is_empty() || !ident(svc) {
                return Err("incomplete NYXID JWT settings".into());
            }
            let mut services = HashMap::new();
            let configured = std::iter::once(svc)
                .chain(agent_service.map(|service| service.id.as_str()))
                .chain(
                    additional
                        .into_iter()
                        .flat_map(|ids| ids.split(',').map(str::trim)),
                );
            for id in configured {
                if !ident(id) {
                    return Err("invalid trusted NyxID service ID".into());
                }
                if !services.contains_key(id) {
                    services.insert(
                        id.to_owned(),
                        ReplayScope::new(
                            store,
                            env,
                            doc! { "issuer": issuer, "audience": aud, "service": id },
                            &["nyxReplay", issuer, aud, id],
                        )?,
                    );
                }
            }
            Some(Proxy {
                issuer: issuer.into(),
                jwks: endpoint(url, LOCAL_CLUSTER)?,
                audience: aud.into(),
                services,
                replay: ReplayGuard::new(store, env)?,
            })
        } else {
            None
        };
        Ok(Self {
            proxy,
            keys: Keys::new(),
        })
    }
    // verus-boundary 95ed4aa7c1d723f6bf48bb119c854ea1520ef9d787b8e5d0d752cceb651cd8a9 Reads the identity token header and signed claims, applies identity_token, identifier, assertion_time and assertion, then claims the ID in its service scope.
    pub async fn verify(&self, http: &reqwest::Client, h: &HeaderMap) -> Result<Value> {
        let proxy = self.proxy.as_ref().ok_or(ApiError(
            StatusCode::SERVICE_UNAVAILABLE,
            "identity_not_configured",
        ))?;
        let token = one(h, "x-nyxid-identity-token")?
            .filter(|v| policy::identity_token(v.len()))
            .ok_or(BAD)?;
        let c = self
            .keys
            .claims(
                http,
                &proxy.jwks,
                &proxy.issuer,
                &proxy.audience,
                token,
                true,
            )
            .await?;
        let iat = c["iat"].as_u64().ok_or(BAD)?;
        let exp = c["exp"].as_u64().ok_or(BAD)?;
        let now = now();
        if !policy::assertion(
            c["aud"] == proxy.audience,
            c.get("token_type").is_some(),
            c["sub"].as_str().is_some_and(ident),
            access_policy::assertion_time(iat, exp, now),
            c.get("nbf").map(|v| v.as_u64()),
            exp,
        ) {
            return Err(BAD);
        }
        let id = c["jti"].as_str().filter(|v| ident(v)).ok_or(BAD)?;
        let service = c["nyx_service_id"].as_str().ok_or(BAD)?;
        let scope = proxy.services.get(service).ok_or(BAD)?;
        scope.claim(&proxy.replay, id, exp).await?;
        Ok(c)
    }
}

#[cfg(test)]
impl Verifier {
    pub fn test_key_url(&mut self, url: Url) {
        self.proxy.as_mut().unwrap().jwks = url;
    }
}

#[cfg(test)]
mod key_tests {
    use super::*;
    use crate::auth::tests::{jwks, signed_with_kid};
    use futures_util::future::join_all;

    #[tokio::test]
    async fn cached_signatures_finish_while_one_rotation_is_in_flight() {
        let cache = Keys::new();
        let fixture: JwkSet = serde_json::from_value(jwks().await.0).unwrap();
        let mut rotated = fixture.clone();
        rotated.keys[0].common.key_id = Some("next".into());
        tokio::time::pause();
        cache
            .key_set(Some("test"), async { Ok(fixture) })
            .await
            .unwrap();
        tokio::time::advance(Duration::from_millis(4999)).await;
        cache
            .key_set(Some("next"), async { panic!("early rotation") })
            .await
            .unwrap();
        tokio::time::advance(Duration::from_millis(1)).await;
        tokio::time::resume();
        let payload = json!({"sub":"user","iss":"issuer","aud":"service","exp":now()+60});
        let token = signed_with_kid(&payload, "test");
        let next_token = signed_with_kid(&payload, "next");
        let http = reqwest::Client::new();
        let uri = Url::parse("http://127.0.0.1:0/unused").unwrap();
        let started = tokio::sync::Notify::new();
        let rotation = cache.key_set(Some("next"), async {
            started.notify_one();
            tokio::time::sleep(Duration::from_secs(5)).await;
            Ok(rotated)
        });
        let readers = async {
            started.notified().await;
            let checks =
                (0..4).map(|_| cache.claims(&http, &uri, "issuer", "service", &token, true));
            let start = Instant::now();
            let claims = tokio::time::timeout(Duration::from_millis(250), join_all(checks))
                .await
                .expect("valid signatures must finish during the provider delay");
            let elapsed = start.elapsed();
            assert!(elapsed < Duration::from_millis(250), "{elapsed:?}");
            eprintln!("4 cached signatures during a 5-second JWKS rotation: {elapsed:?}");
            for claim in claims {
                assert_eq!(claim.unwrap()["sub"], "user");
            }
            cache
                .key_set(Some("next"), async { panic!("duplicate JWKS fetch") })
                .await
        };
        let (first, second) = tokio::join!(rotation, readers);
        assert!(Arc::ptr_eq(&first.unwrap(), &second.unwrap()));
        assert_eq!(
            cache
                .claims(&http, &uri, "issuer", "service", &next_token, true)
                .await
                .unwrap()["sub"],
            "user"
        );
        assert_eq!(
            cache
                .claims(&http, &uri, "issuer", "service", &token, true)
                .await
                .unwrap_err()
                .0,
            StatusCode::UNAUTHORIZED
        );
    }

    #[tokio::test]
    async fn expired_keys_fail_closed_and_failed_or_cancelled_refresh_retries_after_cooldown() {
        let cache = Keys::new();
        let fixture: JwkSet = serde_json::from_value(jwks().await.0).unwrap();
        tokio::time::pause();
        cache
            .key_set(Some("test"), async { Ok(fixture.clone()) })
            .await
            .unwrap();
        tokio::time::advance(Duration::from_millis(299999)).await;
        cache
            .key_set(Some("test"), async { panic!("expired too early") })
            .await
            .unwrap();
        tokio::time::advance(Duration::from_millis(1)).await;
        assert_eq!(
            cache
                .key_set(Some("test"), async { Err(DOWN) })
                .await
                .unwrap_err()
                .0,
            DOWN.0
        );
        assert_eq!(
            cache
                .key_set(Some("test"), async {
                    panic!("retried failed refresh early")
                })
                .await
                .unwrap_err()
                .0,
            DOWN.0
        );
        tokio::time::advance(Duration::from_secs(5)).await;
        {
            let mut pending = Box::pin(cache.key_set(Some("test"), std::future::pending()));
            assert!(futures_util::poll!(pending.as_mut()).is_pending());
        }
        assert_eq!(
            cache
                .key_set(Some("test"), async {
                    panic!("retried cancelled refresh early")
                })
                .await
                .unwrap_err()
                .0,
            DOWN.0
        );
        tokio::time::advance(Duration::from_secs(5)).await;
        assert!(cache
            .key_set(Some("test"), async { Ok(fixture) })
            .await
            .unwrap()
            .find("test")
            .is_some());
    }
}
