use crate::policy;
pub use crate::policy::Route;
use anyhow::{ensure, Context, Result};
use futures_util::StreamExt;
use reqwest::{header, Client, Method, RequestBuilder};
use serde::Deserialize;
use serde_json::Value;
use std::{
    fs,
    net::{Ipv4Addr, SocketAddr},
    sync::{Arc, OnceLock},
    time::Duration,
};
use tokio::net::TcpStream;
use tokio_rustls::{
    rustls::{
        pki_types::{pem::PemObject, CertificateDer},
        ClientConfig, RootCertStore,
    },
    TlsConnector,
};
use tokio_tungstenite::{
    client_async,
    tungstenite::{Error, Message},
};

const HOST: &str = "app.test";
const ORIGIN: &str = "https://app.test:28443";
const LOCAL: SocketAddr = SocketAddr::new(std::net::IpAddr::V4(Ipv4Addr::LOCALHOST), 28443);
pub const TIMEOUT: Duration = Duration::from_secs(22);
pub type Socket = tokio_tungstenite::WebSocketStream<tokio_rustls::client::TlsStream<TcpStream>>;
pub const LIVE: &str = "/api/v1/live/connections";
const SEED: &str = "000000000000000000002710";
const PERSONAL: &str = "/api/v1/threads?space=personal";

#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
struct Session {
    cookie: String,
    subject: String,
}

#[derive(Clone)]
pub struct Lab {
    client: Client,
    tls: TlsConnector,
    session: Option<Session>,
    pub title: String,
    created: Arc<OnceLock<String>>,
}

impl Route {
    // verus-boundary a1f36bd0089ebc04e738c3c4c5f33d787de3c01f5fe00a44028ff6b9d4a71c71 Decodes API response fields, checks the fixed public fixture, and applies live_count to the server snapshot.
    pub fn valid(self, json: &Value) -> bool {
        match self {
            Self::Config => ["name", "permissionNamespace", "layout", "theme"]
                .iter()
                .all(|k| json[*k].as_str().is_some_and(|s| !s.is_empty())),
            Self::Threads | Self::Personal => json["threads"].as_array().is_some_and(|rows| {
                rows.iter()
                    .all(|row| row["id"].is_string() && row["title"].is_string())
            }),
            Self::Seed => {
                json["thread"]["id"] == SEED
                    && json["thread"]["title"] == "Lab thread 10000"
                    && json["thread"]["visibility"] == "public"
            }
            Self::Health => json["status"] == "ok",
            Self::Connections => json["connections"].as_u64().is_some_and(policy::live_count),
            Self::Denied => json["error"] == "sign_in_required",
            Self::Create => false,
        }
    }
}

impl Lab {
    // verus-boundary 3cbf6df60867af0f391d11c01814cddff47a193b7909e9608140a84f33d0087e Reads replacement credentials from disk and gates them on renewal for the original subject.
    pub fn renew(&mut self, path: &str) -> Result<()> {
        let next: Session =
            serde_json::from_slice(&fs::read(path)?).context("invalid session file")?;
        let active = self.session.as_mut().context("missing initial session")?;
        ensure!(
            policy::renewal(active.subject == next.subject, !next.cookie.is_empty()),
            "invalid lab account or empty cookie"
        );
        active.cookie = next.cookie;
        Ok(())
    }

    // verus-boundary 6653f1bee821850bd1647c38850ba501b09e544282d56ab47b757b83ab75d37b Installs the dedicated lab CA and loopback address, disables retries and redirects, and reads the browser session file.
    pub fn open(ca: &str, session: Option<&str>) -> Result<Self> {
        let pem = fs::read(ca).context("read lab CA")?;
        let root = CertificateDer::from_pem_slice(&pem)?;
        let mut roots = RootCertStore::empty();
        roots.add(root)?;
        let config = ClientConfig::builder_with_provider(
            tokio_rustls::rustls::crypto::aws_lc_rs::default_provider().into(),
        )
        .with_safe_default_protocol_versions()?
        .with_root_certificates(roots)
        .with_no_client_auth();
        let client = Client::builder()
            .no_proxy()
            .https_only(true)
            .redirect(reqwest::redirect::Policy::none())
            .retry(reqwest::retry::never())
            .resolve(HOST, LOCAL)
            .tls_backend_preconfigured(config.clone())
            .timeout(TIMEOUT)
            .build()?;

        let session = session
            .map(|path| -> Result<Session> {
                let s: Session =
                    serde_json::from_slice(&fs::read(path)?).context("invalid lab session")?;
                ensure!(
                    !s.cookie.is_empty() && !s.subject.is_empty(),
                    "missing browser session"
                );
                Ok(s)
            })
            .transpose()?;
        Ok(Self {
            client,
            tls: TlsConnector::from(Arc::new(config)),
            session,
            title: String::new(),
            created: Arc::default(),
        })
    }

    // verus-boundary e3ff3270548f6a69a35c11dc230ea017ea6ca8eeb893a29c3d5c4d7f36023587 Installs the new stage title and allocates an independent single-assignment receipt shared by in-flight clients.
    pub fn begin(&mut self, title: String) {
        self.title = title;
        self.created = Arc::default();
    }

    // verus-boundary 64e261640305ea261320e0521970a40dd9fcbf78285091b6408dc3ef195f7b9c Sends the session cookie and origin to the pinned local endpoint. The expected-subject header requires hosted discovery.
    fn authorized(&self, method: Method, path: &str) -> Result<RequestBuilder> {
        let session = self.session.as_ref().context("missing session")?;
        Ok(self
            .client
            .request(method, format!("{ORIGIN}{path}"))
            .header(header::COOKIE, &session.cookie)
            .header(header::ORIGIN, ORIGIN))
    }

    // verus-boundary 32388b3ff8588b97fe56233c229042657d2c0646cc5d75a81ee2fa565d117097 Checks the HTTP thread representation against the submitted title, body, ownership, visibility and canonical ID.
    fn matching(&self, row: &Value) -> bool {
        row["title"] == self.title
            && row["body"] == self.title
            && row["ownerType"] == "personal"
            && self
                .session
                .as_ref()
                .is_some_and(|s| row["ownerId"] == s.subject)
            && row["visibility"] == "private"
            && row["id"]
                .as_str()
                .is_some_and(|id| id.len() == 24 && id.bytes().all(|c| c.is_ascii_hexdigit()))
    }

    /// Check all pages in this dedicated account. A lost POST reply never authorizes
    /// another POST. The caller bounds total read-back time independently of traffic.
    // verus-boundary d702b91693252574ab0d1c6f1c239fc75a32b51eb075549dcdf08a84686df64f Pages through the personal feed and retrieves the saved thread without reissuing the create request.
    pub async fn read_back(&self) -> Result<(u64, bool)> {
        let mut cursor = None::<String>;
        let mut found = 0;
        let mut id = None;
        loop {
            let mut request = self.authorized(Method::GET, PERSONAL)?;
            if let Some(before) = &cursor {
                request = request.query(&[("before", before)]);
            }
            let page: Value = request.send().await?.error_for_status()?.json().await?;
            for row in page["threads"]
                .as_array()
                .context("invalid personal list")?
            {
                if row["title"] == self.title {
                    found += 1;
                    let key = row["id"].as_str().context("missing thread id")?;
                    ensure!(
                        key.len() == 24 && key.bytes().all(|c| c.is_ascii_hexdigit()),
                        "invalid thread id"
                    );
                    id = Some(key.to_owned());
                }
            }
            match page.get("nextCursor") {
                Some(Value::Null) => break,
                Some(Value::String(next)) if cursor.as_ref().is_none_or(|old| next < old) => {
                    cursor = Some(next.clone())
                }
                _ => anyhow::bail!("invalid thread cursor"),
            }
        }
        let Some(id) = id else {
            return Ok((0, false));
        };
        let response = self
            .authorized(Method::GET, &format!("/api/v1/threads/{id}"))?
            .send()
            .await?;
        if response.status() == 404 {
            // The list just returned this ID. A missing detail is a contradiction.
            return Ok((found, false));
        }
        let reply: Value = response.error_for_status()?.json().await?;
        let row = &reply["thread"];
        Ok((
            found,
            self.matching(row)
                && row["id"] == id
                && self.created.get().is_none_or(|saved| saved == &id),
        ))
    }

    // verus-boundary 1e0ddb5a4702879ed2d139c1350443869b701aa55d1588b44b465eed24fbfa84 Sends the route selected by sample, checks the response and retains the first confirmed creation ID.
    pub async fn send(&self, route: Route) -> Result<(u16, bool)> {
        let request = match route {
            Route::Config => self.client.get(format!("{ORIGIN}/api/app")),
            Route::Threads => self.client.get(format!("{ORIGIN}/api/v1/threads")),
            Route::Seed => self.client.get(format!("{ORIGIN}/api/v1/threads/{SEED}")),
            Route::Health => self.client.get(format!("{ORIGIN}/api/healthz")),
            Route::Denied => self.client.get(format!("{ORIGIN}{PERSONAL}")),
            Route::Personal => self.authorized(Method::GET, PERSONAL)?,
            Route::Connections => return self.socket().await,
            Route::Create => {
                let thread = serde_json::json!({
                    "title": self.title, "body": self.title,
                    "ownerType": "personal", "visibility": "private"
                });
                self.authorized(Method::POST, "/api/v1/threads")?
                    .json(&thread)
            }
        };
        let response = request.send().await?;
        let code = response.status().as_u16();
        let body = response.bytes().await?;
        let Ok(json) = serde_json::from_slice::<Value>(&body) else {
            return Ok((code, false));
        };
        let valid = if route == Route::Create {
            let row = &json["thread"];
            code == 201
                && self.matching(row)
                && row["id"]
                    .as_str()
                    .is_some_and(|id| self.created.set(id.to_owned()).is_ok())
        } else {
            let expected = if route == Route::Denied { 401 } else { 200 };
            code == expected && route.valid(&json)
        };
        Ok((code, valid))
    }

    // verus-boundary 03322448230ed5d73fc85bed4c7dc1379c33e4842f86bdf54c43d706dcfa955b Connect TCP to loopback, verify lab TLS and upgrade the selected WebSocket path.
    pub async fn connect(&self, path: &str) -> Result<Socket, Error> {
        let tcp = TcpStream::connect(LOCAL).await?;
        let stream = self
            .tls
            .connect(HOST.try_into().expect("fixed lab DNS name"), tcp)
            .await?;
        Ok(client_async(format!("wss://{HOST}:28443{path}"), stream)
            .await?
            .0)
    }

    // verus-boundary e60167bb1e879ed837f7fce7988f42395078f905282e165e6ea56d54c530e044 Validates the first text frame of the presence socket and sends a close frame.
    async fn socket(&self) -> Result<(u16, bool)> {
        let mut socket = match self.connect(LIVE).await {
            Ok(socket) => socket,
            Err(Error::Http(response)) => return Ok((response.status().as_u16(), false)),
            Err(err) => return Err(err.into()),
        };
        let frame = socket.next().await.context("no snapshot")??;
        let valid = matches!(frame, Message::Text(_))
            && serde_json::from_slice(&frame.into_data())
                .is_ok_and(|json| Route::Connections.valid(&json));
        socket.close(None).await?;
        Ok((101, valid))
    }
}
