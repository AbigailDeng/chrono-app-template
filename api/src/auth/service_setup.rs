use super::*;
use axum::{response::Redirect, Form};

#[derive(Deserialize)]
pub struct SetupForm {
    subject: String,
    lang: String,
}

const UNAVAILABLE: ApiError = ApiError(StatusCode::SERVICE_UNAVAILABLE, "service_unavailable");

// verus-boundary 9a95447c95811b7c8c1be95dcf2ef3d7ebc978193728f5dcadaa004209ba4841 Passes the configured service/slug and hosted browser to setup_binding, checks the HTTP Origin and applies setup_subject to the sealed session before retrieving a token and redirecting.
pub async fn start(
    State(app): State<App>,
    headers: HeaderMap,
    Form(form): Form<SetupForm>,
) -> Result<Redirect> {
    let service = app
        .config
        .agent_service
        .as_ref()
        .and_then(|service| service.catalog_slug.as_deref().map(|slug| (service, slug)));
    let browser = app.browser.as_ref();
    let ((service, slug), browser) =
        policy::setup_binding(service, browser, browser.is_some_and(Browser::hosted))
            .ok_or(MISSING)?;
    browser.origin(&headers)?;
    let notice = |message| Redirect::to(&account(Some(&form.lang), Some(message)));
    let Some(session) = browser
        .read::<Session>(&headers, "session")
        .filter(|s| policy::setup_subject(&s.user.subject, &form.subject))
    else {
        return Ok(notice("serviceSignIn"));
    };
    let actor = Actor {
        user: session.user,
        kind: "browser",
        permission_claims: None,
        grant: session.grant,
        token: None,
    };
    let result = async {
        let token = actor.verified_token(&app).await?;
        destination(&app, &token, service, slug, &browser.origin).await
    }
    .await;
    Ok(match result {
        Ok(url) => Redirect::to(url.as_str()),
        Err(ApiError(StatusCode::UNAUTHORIZED, _)) => notice("serviceSignIn"),
        Err(_) => notice("serviceUnavailable"),
    })
}

// verus-boundary 6459a36b9f96d27c101f44e5b3a32f1549a136873d7ea21ca62811ac9d49edb0 Applies org_reply to the HTTP status of every typed management reply before its body is used, without exposing provider bodies.
fn provider_reply<T>(
    reply: std::result::Result<nyxid_api::Reply<T>, nyxid_api::Error>,
) -> Result<T> {
    let (status, body) = match reply {
        Ok(reply) => (reply.status, Some(reply.body)),
        Err(nyxid_api::Error::Http(refusal)) => (refusal.status, None),
        Err(_) => return Err(UNAVAILABLE),
    };
    match policy::org_reply(status.as_u16(), false) {
        policy::OrgReply::Read => body.ok_or(UNAVAILABLE),
        policy::OrgReply::SignIn => Err(LOGIN),
        _ => Err(UNAVAILABLE),
    }
}

// verus-boundary 7e15b60afb85c94c2aaf99f0c6956767722ec5f2ea5a39831c69c1cf47829f92 Uses caller-specific typed management requests, applies full_inventory, personal_key, inventory_key and connection, and validates catalog_destination and hosted_link before redirecting.
pub(super) async fn destination(
    app: &App,
    token: &str,
    service: &catalog::AgentService,
    slug: &str,
    origin: &str,
) -> Result<Url> {
    let root = app.org_base.join("/").map_err(|_| UNAVAILABLE)?;
    let client = nyxid_api::Client::new(
        root.as_str(),
        identity::Transport(app.http.clone()),
        nyxid_api::Credential::Bearer(token.to_owned().into()),
    )
    .map_err(|_| UNAVAILABLE)?
    .with_limits(Duration::from_secs(8), 20 * 1024 * 1024);
    let inventory = provider_reply(client.provision_and_list_keys(&Default::default()).await)?;
    let inventory = policy::full_inventory(match inventory {
        nyxid_api::KeyListReadResponse::KeyListResponse(list) => {
            policy::InventoryAnswer::Full(list)
        }
        _ => policy::InventoryAnswer::MetadataOnly,
    })
    .ok_or(UNAVAILABLE)?;
    let mut personal = Vec::new();
    for key in inventory.keys {
        let personal_source = policy::personal_key(match key.credential_source {
            nyxid_api::CredentialSourceResponse::Personal {} => policy::KeyOwner::Person,
            nyxid_api::CredentialSourceResponse::Org { .. } => policy::KeyOwner::Organization,
            nyxid_api::CredentialSourceResponse::Unknown(_) => policy::KeyOwner::Unknown,
        })
        .ok_or(UNAVAILABLE)?;
        match policy::inventory_key(
            key.catalog_service_id.as_deref() == Some(&service.id),
            key.catalog_service_slug.as_deref().map(|s| s == slug),
            personal_source,
        ) {
            policy::Inventory::Conflict => return Err(UNAVAILABLE),
            policy::Inventory::Personal => personal.push(key),
            policy::Inventory::Ignore => (),
        }
    }
    let mut setup = Url::parse("https://nyxid.ai/keys").unwrap();
    match access_policy::connection(
        personal.len(),
        personal.first().is_some_and(|k| k.is_active),
    ) {
        access_policy::Connect::Existing => {
            let key = personal.first().ok_or(UNAVAILABLE)?;
            setup.query_pairs_mut().extend_pairs([
                ("tab", "nyxid"),
                ("action", "setup-agent"),
                ("service", &key.id),
            ]);
            return Ok(setup);
        }
        access_policy::Connect::Hosted => (),
        access_policy::Connect::Manage => {
            setup
                .path_segments_mut()
                .unwrap()
                .extend(["services", &format!("catalog:{}", service.id)]);
            return Ok(setup);
        }
    }

    let entry = provider_reply(client.get_catalog_entry(slug).await)?;
    let base_url = Url::parse(&entry.base_url).map_err(|_| UNAVAILABLE)?;
    if !policy::catalog_destination(
        entry.slug == slug,
        base_url.as_str().trim_end_matches('/') == origin,
    ) {
        return Err(UNAVAILABLE);
    }
    let link = provider_reply(
        client
            .create_catalog_link(&nyxid_api::CreateConnectLinkRequest {
                service_slug: slug.to_owned(),
                ..Default::default()
            })
            .await,
    )?;
    let url = endpoint(link.connect_url.expose(), false).map_err(|_| UNAVAILABLE)?;
    let secret = url
        .path()
        .strip_prefix("/connect/nyx_clk_")
        .ok_or(UNAVAILABLE)?;
    if !policy::hosted_link(
        url.origin().ascii_serialization() == "https://nyxid.ai",
        policy::valid_text(policy::Text::ConnectSecret, secret.as_bytes()),
    ) {
        return Err(UNAVAILABLE);
    }
    Ok(url)
}
