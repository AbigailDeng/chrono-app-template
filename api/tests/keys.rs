use super::*;
use crate::auth::tests::{jwks, signed_with_kid, MockServer};
use futures_util::future::join_all;
use std::sync::atomic::{AtomicUsize, Ordering};
use tokio::time::sleep;

const ISSUER: &str = "https://issuer.example";

fn assertion(kid: &str) -> String {
    signed_with_kid(
        &json!({"sub":"user","iss":ISSUER,"aud":"service","exp":now()+60,
        "iat":now(),"jti":"fixture","nyx_service_id":"service"}),
        kid,
    )
}

fn services() -> [Service; 1] {
    [Service {
        id: "service".into(),
        audience: "service".into(),
    }]
}

fn verifier(keys: &MockServer, lifetime: u64) -> NyxId {
    NyxId::builder(ISSUER)
        .endpoint(nyxid_client::Endpoint::PublicKeys, keys.url.as_str())
        .question_timeout(Duration::from_secs(8))
        .key_cache_lifetime(Duration::from_secs(lifetime))
        .transport(Transport(reqwest::Client::new()))
        .build()
        .unwrap()
}

#[tokio::test]
async fn cached_signatures_finish_while_one_rotation_is_in_flight() {
    let calls = Arc::new(AtomicUsize::new(0));
    let started = Arc::new(tokio::sync::Notify::new());
    let keys = MockServer::start(Router::new().route(
        "/",
        get({
            let calls = calls.clone();
            let started = started.clone();
            move || {
                let started = started.clone();
                let rotated = calls.fetch_add(1, Ordering::SeqCst) > 0;
                async move {
                    let mut reply = jwks().await;
                    if rotated {
                        reply.0["keys"][0]["kid"] = json!("next");
                        let body = futures_util::stream::once(async move {
                            started.notify_one();
                            sleep(Duration::from_secs(5)).await;
                            Ok::<_, std::io::Error>(serde_json::to_vec(&reply.0).unwrap())
                        });
                        return axum::body::Body::from_stream(body).into_response();
                    }
                    reply.into_response()
                }
            }
        }),
    ))
    .await;
    let cache = verifier(&keys, 300);
    let services = services();
    let token = assertion("test");
    let next = assertion("next");
    assert_eq!(
        cache
            .identity(&services, &token)
            .await
            .unwrap()
            .repeatable()
            .subject,
        "user"
    );
    assert!(cache.identity(&services, &next).await.is_err());
    assert_eq!(calls.load(Ordering::SeqCst), 1);
    sleep(Duration::from_millis(5050)).await;
    let readers = async {
        started.notified().await;
        let checks = (0..4).map(|_| cache.identity(&services, &token));
        let claims = tokio::time::timeout(Duration::from_millis(250), join_all(checks))
            .await
            .expect("valid signatures must finish during rotation");
        for claim in claims {
            assert_eq!(claim.unwrap().repeatable().subject, "user");
        }
        cache.identity(&services, &next).await
    };
    let (first, second) = tokio::join!(cache.identity(&services, &next), readers);
    assert_eq!(first.unwrap().repeatable().subject, "user");
    assert_eq!(second.unwrap().repeatable().subject, "user");
    assert!(cache.identity(&services, &next).await.is_ok());
    assert!(matches!(
        cache.identity(&services, &token).await,
        Err(nyxid_client::Error::Refused(_))
    ));
    assert_eq!(calls.load(Ordering::SeqCst), 2);
}

#[tokio::test]
async fn expired_keys_fail_closed_and_failed_refresh_retries_after_cooldown() {
    let calls = Arc::new(AtomicUsize::new(0));
    let keys = MockServer::start(Router::new().route(
        "/",
        get({
            let calls = calls.clone();
            move || {
                let fail = calls.fetch_add(1, Ordering::SeqCst) == 1;
                async move {
                    if fail {
                        return StatusCode::SERVICE_UNAVAILABLE.into_response();
                    }
                    jwks().await.into_response()
                }
            }
        }),
    ))
    .await;
    let cache = verifier(&keys, 5);
    let token = assertion("test");
    let services = services();
    let check = || cache.identity(&services, &token);
    assert!(check().await.is_ok());
    sleep(Duration::from_secs(4)).await;
    assert!(check().await.is_ok());
    assert_eq!(calls.load(Ordering::SeqCst), 1);
    sleep(Duration::from_millis(1050)).await;
    for _ in 0..2 {
        assert!(matches!(
            check().await,
            Err(nyxid_client::Error::Unavailable(_))
        ));
        assert_eq!(calls.load(Ordering::SeqCst), 2);
    }
    sleep(Duration::from_millis(1050)).await;
    assert!(check().await.is_ok());
    assert_eq!(calls.load(Ordering::SeqCst), 3);
}
