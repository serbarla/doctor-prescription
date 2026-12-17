use axum::http::{Method, StatusCode};
use diesel::connection::SimpleConnection;
use serde_json::{json, Value};

use crate::auth_server::AuthError;
use crate::db;
use crate::prescription_authorization_tests::{actor, dispatch, fixture, http_router};
use crate::service::{self, ActorContext, TemplateVersionInput};
use crate::template_sharing::{list_template_shares, submit_template_share, transition_template_share};

pub(super) const PRIVATE_ASSET: &str = "share-test-private-logo";

pub(super) async fn doctor_template(
    pool: &db::DbPool,
    author: &ActorContext,
    client_id: &str,
) -> db::Template {
    service::create_template(pool, author, "Sharing fixture".into(), None, Some(client_id.into()), None)
        .await
        .unwrap()
}

pub(super) fn install_private_assets(pool: &db::DbPool) {
    pool.get().unwrap().batch_execute("\
        INSERT INTO assets (id,clinic_id,object_key,owner_type,owner_id,kind,content_type,size_bytes,sha256,status,created_at,updated_at) VALUES\
        ('share-test-private-logo','c','sharing/logo','doctor','da','logo','image/png',1,'0000000000000000000000000000000000000000000000000000000000000000','ready','2026','2026'),\
        ('share-test-later-logo','c','sharing/later','doctor','da','logo','image/png',1,'0000000000000000000000000000000000000000000000000000000000000000','ready','2026','2026');\
    ").unwrap();
}

fn version_input(label: &str, logo: Option<&str>) -> TemplateVersionInput {
    let mut document = crate::forms::TemplateDocument::default();
    document.letterhead.clinic_details = label.into();
    document.letterhead.logo_asset_id = logo.map(str::to_owned);
    TemplateVersionInput { doc_json: serde_json::to_string(&document).unwrap(), theme: None }
}

pub(super) async fn publish(
    pool: &db::DbPool,
    author: &ActorContext,
    template: &db::Template,
    label: &str,
    logo: Option<&str>,
) -> db::TemplateVersion {
    let version = service::create_template_version(pool, author, template.id.clone(), version_input(label, logo))
        .await
        .unwrap();
    service::publish_template_version(pool, author, template.id.clone(), version.id.clone())
        .await
        .unwrap();
    version
}

async fn api(
    app: &axum::Router,
    who: &str,
    method: Method,
    path: &str,
    data: Option<Value>,
    expected: StatusCode,
) -> Value {
    let response = dispatch(app, Some(who), method, path, data).await;
    let status = response.status();
    let bytes = axum::body::to_bytes(response.into_body(), usize::MAX).await.unwrap();
    assert_eq!(status, expected, "{who} {path}: {}", String::from_utf8_lossy(&bytes));
    serde_json::from_slice(&bytes).unwrap()
}

async fn assert_assets(pool: &db::DbPool, who: &str, expected: &[&str]) {
    let actor = actor(pool, who);
    let (rows, _) = service::list_assets(pool, &actor).await.unwrap();
    for id in [PRIVATE_ASSET, "share-test-later-logo"] {
        let visible = expected.contains(&id);
        assert_eq!(rows.iter().any(|row| row.id == id), who == "a", "asset list: {who} {id}");
        let direct = service::asset_for_read(pool, &actor, id.into()).await;
        if visible {
            assert_eq!(direct.unwrap().id, id);
        } else {
            assert!(matches!(direct, Err(AuthError::NotFound(_) | AuthError::Forbidden(_))), "asset direct: {who} {id}");
        }
    }
}

#[tokio::test]
async fn only_approved_versions_and_their_assets_are_visible_in_the_approving_clinic() {
    let pool = fixture().await;
    let app = http_router(&pool);
    let author = actor(&pool, "a");
    let admin = actor(&pool, "admin");
    install_private_assets(&pool);
    let template = doctor_template(&pool, &author, "shared-template").await;
    let path = format!("/api/templates/{}", template.id);
    let first = publish(&pool, &author, &template, "Private version one", Some(PRIVATE_ASSET)).await;
    let pending = api(&app, "a", Method::POST, "/api/template-shares", Some(json!({"version_id": first.id})), StatusCode::OK).await;
    let share_id = pending["id"].as_str().unwrap().to_owned();
    let share_path = format!("/api/template-shares/{share_id}");
    assert_eq!(pending["status"], "pending");

    for (who, review, withdraw) in [("admin", true, false), ("a", false, true)] {
        let shares = api(&app, who, Method::GET, "/api/template-shares", None, StatusCode::OK).await;
        assert_eq!(shares["shares"], json!([{
            "id": share_id, "templateId": template.id, "versionId": first.id,
            "templateName": template.name, "versionNo": 1, "status": "pending",
            "canReview": review, "canWithdraw": withdraw
        }]));
    }
    for who in ["b", "n", "x"] {
        let response = dispatch(&app, Some(who), Method::GET, "/api/template-shares", None).await;
        match response.status() {
            StatusCode::OK => {
                let bytes = axum::body::to_bytes(response.into_body(), usize::MAX).await.unwrap();
                assert_eq!(serde_json::from_slice::<Value>(&bytes).unwrap()["shares"], json!([]));
            }
            StatusCode::FORBIDDEN | StatusCode::NOT_FOUND => (),
            status => panic!("unexpected share list status for {who}: {status}"),
        }
    }
    for who in ["admin", "b", "n", "x"] {
        api(&app, who, Method::GET, &path, None, StatusCode::NOT_FOUND).await;
        let list = api(&app, who, Method::GET, "/api/templates", None, StatusCode::OK).await;
        assert!(!list["templates"].as_array().unwrap().iter().any(|row| row["id"] == template.id));
        assert_assets(&pool, who, &[]).await;
    }
    assert_assets(&pool, "a", &[PRIVATE_ASSET, "share-test-later-logo"]).await;
    let asset_url = format!("/api/assets/{PRIVATE_ASSET}/url");
    api(&app, "b", Method::GET, &asset_url, None, StatusCode::NOT_FOUND).await;
    let peer = actor(&pool, "b");
    let peer_template = doctor_template(&pool, &peer, "peer-template").await;
    assert!(matches!(
        service::create_template_version(&pool, &peer, peer_template.id.clone(), version_input("Forged pin", Some(PRIVATE_ASSET))).await,
        Err(AuthError::NotFound(_) | AuthError::Forbidden(_) | AuthError::BadRequest(_))
    ));

    let approved = api(&app, "admin", Method::POST, &share_path, Some(json!({"action":"approve"})), StatusCode::OK).await;
    assert_eq!(approved["status"], "approved");
    let asset = api(&app, "n", Method::GET, &asset_url, None, StatusCode::OK).await;
    assert_eq!(asset["url"], format!("/api/assets/{PRIVATE_ASSET}/content"));
    assert!(asset["expiresIn"].is_null());
    let peer_draft = service::create_template_version(&pool, &peer, peer_template.id.clone(), version_input("Own draft", None)).await.unwrap();
    assert!(matches!(
        service::update_template_version(&pool, &peer, peer_template.id, peer_draft.id, version_input("Forged approved pin", Some(PRIVATE_ASSET))).await,
        Err(AuthError::BadRequest(_))
    ));
    let later = publish(&pool, &author, &template, "Private version two", Some("share-test-later-logo")).await;
    for who in ["b", "n", "admin"] {
        let detail = api(&app, who, Method::GET, &path, None, StatusCode::OK).await;
        assert_eq!(detail["shared"], true);
        assert_eq!(detail["currentVersion"]["id"], first.id);
        assert_eq!(detail["versions"].as_array().unwrap().len(), 1);
        assert_eq!(detail["versions"][0]["id"], first.id);
        assert!(detail["versions"][0]["docJson"].as_str().unwrap().contains("Private version one"));
        assert!(!detail.to_string().contains("Private version two"));
        let list = api(&app, who, Method::GET, "/api/templates", None, StatusCode::OK).await;
        let row = list["templates"].as_array().unwrap().iter().find(|row| row["id"] == template.id).unwrap();
        assert_eq!(row["shared"], true);
        assert_eq!(row["currentVersionId"], first.id);
        assert_assets(&pool, who, &[PRIVATE_ASSET]).await;
        let recipient = actor(&pool, who);
        assert!(service::create_template_version(&pool, &recipient, template.id.clone(), version_input("Do not write", None)).await.is_err());
        assert!(service::update_template_version(&pool, &recipient, template.id.clone(), later.id.clone(), version_input("Do not edit", None)).await.is_err());
        assert!(service::publish_template_version(&pool, &recipient, template.id.clone(), first.id.clone()).await.is_err());
    }
    let owner = api(&app, "a", Method::GET, &path, None, StatusCode::OK).await;
    assert_eq!(owner["shared"], false);
    assert_eq!(owner["currentVersionId"], later.id);
    assert_eq!(owner["versions"].as_array().unwrap().len(), 2);
    assert_assets(&pool, "x", &[]).await;
    api(&app, "x", Method::GET, &path, None, StatusCode::NOT_FOUND).await;
    let denied = dispatch(&app, Some("s"), Method::GET, &path, None).await;
    assert!(matches!(denied.status(), StatusCode::NOT_FOUND | StatusCode::FORBIDDEN));
    assert_assets(&pool, "s", &[]).await;

    let later_share = submit_template_share(&pool, &author, later.id.clone()).await.unwrap();
    transition_template_share(&pool, &admin, later_share.id.clone(), "approve".into()).await.unwrap();
    let detail = api(&app, "b", Method::GET, &path, None, StatusCode::OK).await;
    assert_eq!(detail["currentVersionId"], later.id);
    assert_eq!(detail["versions"].as_array().unwrap().len(), 2);
    assert_assets(&pool, "b", &[PRIVATE_ASSET, "share-test-later-logo"]).await;
    transition_template_share(&pool, &admin, later_share.id, "revoke".into()).await.unwrap();
    let detail = api(&app, "b", Method::GET, &path, None, StatusCode::OK).await;
    assert_eq!(detail["currentVersionId"], first.id);
    assert_eq!(detail["versions"].as_array().unwrap().len(), 1);
    assert_eq!(detail["versions"][0]["id"], first.id);
    assert_assets(&pool, "b", &[PRIVATE_ASSET]).await;
    transition_template_share(&pool, &admin, share_id, "revoke".into()).await.unwrap();
    api(&app, "b", Method::GET, &path, None, StatusCode::NOT_FOUND).await;
    assert_assets(&pool, "b", &[]).await;
    api(&app, "b", Method::GET, &asset_url, None, StatusCode::NOT_FOUND).await;
}

#[tokio::test]
async fn share_transitions_check_actor_clinic_and_state_before_idempotency() {
    let pool = fixture().await;
    let author = actor(&pool, "a");
    let peer = actor(&pool, "b");
    let outsider = actor(&pool, "x");
    let admin = actor(&pool, "admin");
    let mut foreign_admin = actor(&pool, "admin");
    {
        let mut conn = pool.get().unwrap();
        conn.batch_execute("INSERT INTO clinic_members(clinic_id,profile_id,role,created_at,updated_at) VALUES ('other','admin','administrator','2026','2026')").unwrap();
        foreign_admin.member = db::find_membership(&mut conn, "other", "admin").unwrap();
        foreign_admin.clinic = db::find_clinic_by_id(&mut conn, "other").unwrap();
    }
    let template = doctor_template(&pool, &author, "transition-template").await;
    let foreign_template = doctor_template(&pool, &outsider, "foreign-template").await;
    let foreign_version = publish(&pool, &outsider, &foreign_template, "Foreign", None).await;
    assert!(submit_template_share(&pool, &author, foreign_version.id.clone()).await.is_err());
    let foreign_share = submit_template_share(&pool, &outsider, foreign_version.id).await.unwrap();
    assert!(transition_template_share(&pool, &admin, foreign_share.id.clone(), "approve".into()).await.is_err());
    assert_eq!(transition_template_share(&pool, &foreign_admin, foreign_share.id, "approve".into()).await.unwrap().status, "approved");

    let draft = service::create_template_version(&pool, &author, template.id.clone(), version_input("Draft only", None)).await.unwrap();
    assert!(submit_template_share(&pool, &author, draft.id).await.is_err());
    assert!(submit_template_share(&pool, &author, "forged-version".into()).await.is_err());
    assert!(submit_template_share(&pool, &author, "v".into()).await.is_err());
    assert!(transition_template_share(&pool, &admin, "forged-share".into(), "approve".into()).await.is_err());
    for (label, action, terminal, reviewer, preapprove) in [
        ("Rejection", "reject", "rejected", &admin, false),
        ("Pending withdrawal", "withdraw", "withdrawn", &author, false),
        ("Approved withdrawal", "withdraw", "withdrawn", &author, true),
        ("Revocation", "revoke", "revoked", &admin, true),
    ] {
        let version = publish(&pool, &author, &template, label, None).await;
        for wrong in [&peer, &outsider, &admin] {
            assert!(submit_template_share(&pool, wrong, version.id.clone()).await.is_err());
        }
        let share = submit_template_share(&pool, &author, version.id.clone()).await.unwrap();
        assert_eq!(share.status, "pending");
        assert!(matches!(submit_template_share(&pool, &author, version.id.clone()).await, Err(AuthError::Conflict(_))));
        for (wrong, requested) in [(&foreign_admin, "approve"), (&peer, "approve"), (&author, "approve"), (&peer, "withdraw"), (&admin, "withdraw"), (&admin, "revoke"), (&admin, "invalid")] {
            assert!(transition_template_share(&pool, wrong, share.id.clone(), requested.into()).await.is_err(), "{label}: {requested}");
        }
        assert_eq!(list_template_shares(&pool, &admin).await.unwrap().into_iter().find(|row| row.id == share.id).unwrap().status, "pending");
        if preapprove {
            for _ in 0..2 {
                assert_eq!(transition_template_share(&pool, &admin, share.id.clone(), "approve".into()).await.unwrap().status, "approved");
            }
            assert!(transition_template_share(&pool, &foreign_admin, share.id.clone(), "approve".into()).await.is_err());
            assert!(transition_template_share(&pool, &admin, share.id.clone(), "reject".into()).await.is_err());
            assert!(service::get_template(&pool, &peer, template.id.clone()).await.is_ok());
        }
        for _ in 0..2 {
            assert_eq!(transition_template_share(&pool, reviewer, share.id.clone(), action.into()).await.unwrap().status, terminal);
        }
        assert!(transition_template_share(&pool, &peer, share.id.clone(), action.into()).await.is_err());
        assert!(transition_template_share(&pool, &foreign_admin, share.id.clone(), action.into()).await.is_err());
        assert!(transition_template_share(&pool, &admin, share.id.clone(), "approve".into()).await.is_err());
        assert!(submit_template_share(&pool, &author, version.id).await.is_err());
        assert_eq!(list_template_shares(&pool, &admin).await.unwrap().into_iter().find(|row| row.id == share.id).unwrap().status, terminal);
        assert!(matches!(service::get_template(&pool, &peer, template.id.clone()).await, Err(AuthError::NotFound(_))));
    }
}

#[tokio::test]
async fn template_client_id_replay_remains_owner_only_before_and_after_approval() {
    let pool = fixture().await;
    let author = actor(&pool, "a");
    let outsider = actor(&pool, "x");
    let admin = actor(&pool, "admin");
    let original = doctor_template(&pool, &author, "owned-client-id").await;
    let foreign = doctor_template(&pool, &outsider, "foreign-client-id").await;
    let published = publish(&pool, &author, &original, "Replay fixture", None).await;
    let share = submit_template_share(&pool, &author, published.id.clone()).await.unwrap();
    for action in [None, Some("approve"), Some("revoke")] {
        if let Some(action) = action {
            transition_template_share(&pool, &admin, share.id.clone(), action.into()).await.unwrap();
        }
        for (who, key) in [("b", "owned-client-id"), ("x", "owned-client-id"), ("admin", "owned-client-id"), ("a", "foreign-client-id")] {
            let result = service::create_template(&pool, &actor(&pool, who), "Do not overwrite".into(), None, Some(key.into()), None).await;
            assert!(matches!(result, Err(AuthError::NotFound(_) | AuthError::Forbidden(_) | AuthError::Conflict(_))), "{who} replayed {key}");
        }
        for (owner, key, expected) in [(&author, "owned-client-id", &original), (&outsider, "foreign-client-id", &foreign)] {
            let replay = service::create_template(&pool, owner, "Do not overwrite".into(), None, Some(key.into()), None).await.unwrap();
            assert_eq!(replay.id, expected.id);
            assert_eq!(replay.name, expected.name);
            assert_eq!(replay.owner_id, expected.owner_id);
        }
        let (record, versions) = service::get_template(&pool, &author, original.id.clone()).await.unwrap();
        assert_eq!(record.current_version_id.as_deref(), Some(published.id.as_str()));
        assert_eq!(versions.len(), 1);
    }
}
