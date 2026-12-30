use super::*;
use crate::auth_policy as policy;
use crate::replay::ReplayGuard;
use crate::replay_bridge::ReplayScope;
use mongodb::bson::doc;
use nyxid_client::{NyxId, Service, StoreUnavailable};
use url::Url;
pub const BAD: ApiError = ApiError(StatusCode::UNAUTHORIZED, "invalid_identity");
pub const DOWN: ApiError = ApiError(StatusCode::SERVICE_UNAVAILABLE, "identity_unavailable");
pub const LOCAL_CLUSTER: bool = cfg!(all(feature = "local-cluster", debug_assertions));
pub(super) const QUESTION_TIMEOUT: Duration = Duration::from_secs(8);

// verus-boundary 975335d0fd8db77b90f83d334566c3b4832a475a683b845ab40fb4b8c8ab95a9 Holds the caller's absolute deadline while the SDK queues and runs one UserInfo request.
pub(super) fn profile_deadline() -> &'static tokio::task::LocalKey<tokio::time::Instant> {
    tokio::task_local! { static DEADLINE: tokio::time::Instant; }
    &DEADLINE
}

// verus-boundary 170c85ed5150cf2d7f3b4d8c7a00b697735242348399f251eb6bb48232f8a7ab Configures the NyxID issuer, access audience, public keys, UserInfo address, key lifetime and HTTP transport.
pub fn client(a: &App, issuer: &str, jwks: &Url) -> Result<nyxid_client::Builder> {
    let profile = a.org_base.join("/oauth/userinfo").map_err(|_| DOWN)?;
    let names: &[&str] = if policy::public_issuer(issuer) {
        &policy::PUBLIC_ISSUERS
    } else {
        &[issuer]
    };
    Ok(nyxid_client::NyxId::builder(issuer)
        .issuers(names.iter().copied())
        .audiences(names.iter().copied())
        .endpoint(nyxid_client::Endpoint::PublicKeys, jwks.as_str())
        .endpoint(nyxid_client::Endpoint::UserInfo, profile.as_str())
        .question_timeout(QUESTION_TIMEOUT)
        .key_cache_lifetime(Duration::from_secs(300))
        .transport(Transport(a.http.clone())))
}

#[derive(Clone)]
pub(crate) struct Transport(pub reqwest::Client);

// An ordinary account inventory request can provision services, even though it uses GET.
const PROVISION_AND_LIST_KEYS: &str = "/api/v1/keys";

#[derive(Clone)]
struct ReadContext {
    request_id: Option<String>,
    subscriber: summer::tracing::Dispatch,
}

impl nyxid_client::Transport for Transport {
    // verus-boundary b6fbe9997e71de2bab4d4c76d84b2c743c0623bd19456d074b2c3271e6583caa Captures the local tracing dispatcher and request ID before NyxID spawns a shared key fetch.
    fn key_request_context(&self) -> axum::http::Extensions {
        let mut context = axum::http::Extensions::new();
        context.insert(ReadContext {
            request_id: crate::http_request_id().try_with(Clone::clone).ok(),
            subscriber: summer::tracing::dispatcher::get_default(Clone::clone),
        });
        context
    }

    // verus-boundary b17aee64214d1d7364b214a3afe6fb4752c26ec1edd60ef3dcb6e1911cd2f80a Converts the HTTP request for reqwest, selects a fixed log operation and restores the tracing context for key reads.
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
            PROVISION_AND_LIST_KEYS => "keys",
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
    // verus-boundary ed54d08eaa20b88d8df31f0653a5ce751a0127b7466544cd3b6aa205757cebf3 Bounds reqwest headers and body reads by the scoped or local deadline, supplies the method and provisioning path to repeatable_identity_read and logs outcomes without credentials.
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
        let deadline = profile_deadline()
            .try_with(|deadline| *deadline)
            .unwrap_or(start + QUESTION_TIMEOUT);
        let get = request.method() == reqwest::Method::GET;
        let repeatable =
            policy::repeatable_identity_read(get, request.url().path() == PROVISION_AND_LIST_KEYS);
        let mut attempt = 1;
        let mut request = request;
        loop {
            let first_read = repeatable && attempt == 1;
            let until = if first_read {
                deadline.min(start + Duration::from_secs(4))
            } else {
                deadline
            };
            let backup = first_read.then(|| request.try_clone()).flatten();
            let result = timeout_at(until, self.0.execute(request)).await;
            let retry = repeatable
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

// verus-boundary 18f6afdf4d0577f23d199385732075fd872497c11d4e10146a6e7b1f6642e75b Reads the system clock in whole Unix seconds.
pub fn now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .expect("system time")
        .as_secs()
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

// verus-boundary bc192aba7045799801250eae7adf6cfd97702500c1c03cc360c711d5d9082633 Maps NyxID refusals and unavailable identity or replay stores to the app HTTP errors.
pub fn failure(error: nyxid_client::Error) -> ApiError {
    match error {
        nyxid_client::Error::Refused(_) => BAD,
        _ => DOWN,
    }
}

// Old and new replicas must claim the same signed jti in the same service scope.
// The library's default digest would give a second use during a rolling upgrade.
struct Replay<'a> {
    scope: &'a ReplayScope,
    guard: &'a ReplayGuard,
    id: String,
    expires: u64,
}

impl nyxid_client::SeenOnce for Replay<'_> {
    // verus-boundary 08f2a562b82fdcf33162f4a56ad663286fe98fd407a50cf655194182b29480b8 Passes the signed jti and expiry to the existing service-scoped ReplayScope and maps a duplicate or unavailable store to SeenOnce.
    async fn claim(&self, _: &str, _: i64) -> std::result::Result<bool, StoreUnavailable> {
        match self.scope.claim(self.guard, &self.id, self.expires).await {
            Ok(()) => Ok(true),
            Err(ApiError(StatusCode::UNAUTHORIZED, _)) => Ok(false),
            Err(_) => Err(StoreUnavailable),
        }
    }
}

struct Proxy {
    issuer: String,
    jwks: Url,
    entries: Vec<Service>,
    services: HashMap<String, ReplayScope>,
    replay: ReplayGuard,
}

pub struct Verifier {
    proxy: Option<Proxy>,
    nyxid: tokio::sync::OnceCell<NyxId>,
}
impl Verifier {
    // verus-boundary 33359b2e6c738638430c4886dc0fbf9f68b1ccb63ba9bb45c5024a3c258b96ed Reads the initialization state of the optional proxy service registry.
    pub fn configured(&self) -> bool {
        self.proxy.is_some()
    }

    // verus-boundary b2b21cb7bf25789df0f17b6b094235ff20d6f8b3b3204e2af2dbd038899f2cef Loads environment settings, validates trusted endpoints and identifiers, and opens the shared collection for distinct service scopes.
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
                entries: services
                    .keys()
                    .map(|id| Service {
                        id: id.clone(),
                        audience: aud.into(),
                    })
                    .collect(),
                services,
                replay: ReplayGuard::new(store, env)?,
            })
        } else {
            None
        };
        Ok(Self {
            proxy,
            nyxid: tokio::sync::OnceCell::new(),
        })
    }
    // verus-boundary dff22e0234ee7efcca4b7433d391d14e25d11f790f0f3e359be27cab490c380c Checks the proxy assertion with identity, applies identifier and assertion_time, and calls once with the service replay store.
    pub async fn verify(
        &self,
        a: &App,
        h: &HeaderMap,
    ) -> Result<(&NyxId, &str, nyxid_client::Identity)> {
        let proxy = self.proxy.as_ref().ok_or(ApiError(
            StatusCode::SERVICE_UNAVAILABLE,
            "identity_not_configured",
        ))?;
        let token = one(h, "x-nyxid-identity-token")?
            .filter(|v| policy::identity_token(v.len()))
            .ok_or(BAD)?;
        let client = self
            .nyxid
            .get_or_try_init(|| async {
                client(a, &proxy.issuer, &proxy.jwks)?
                    .build()
                    .map_err(|_| DOWN)
            })
            .await?;
        let assertion = client
            .identity(&proxy.entries, token)
            .await
            .map_err(failure)?;
        let issued = assertion
            .issued()
            .and_then(|t| t.try_into().ok())
            .ok_or(BAD)?;
        let expires = assertion.expires().try_into().map_err(|_| BAD)?;
        if !access_policy::assertion_time(issued, expires, now()) || !ident(assertion.replay_id()) {
            return Err(BAD);
        }
        let replay = Replay {
            scope: proxy.services.get(assertion.service()).ok_or(BAD)?,
            guard: &proxy.replay,
            id: assertion.replay_id().to_owned(),
            expires,
        };
        let identity = assertion.once(&replay).await.map_err(failure)?;
        if !ident(&identity.subject) {
            return Err(BAD);
        }
        Ok((client, &proxy.issuer, identity))
    }
}

#[cfg(test)]
impl Verifier {
    pub fn test_key_url(&mut self, url: Url) {
        self.proxy.as_mut().unwrap().jwks = url;
    }
}

#[cfg(test)]
#[path = "../tests/keys.rs"]
mod key_tests;
