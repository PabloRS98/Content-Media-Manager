use axum::{
    body::Body,
    http::{header, Request, StatusCode},
};
use http_body_util::BodyExt;
use mc_core::config::{AppSettings, BootstrapConfig};
use mc_core::models::{MediaStatus, MediaType};
use mc_core::repo::{create_item, create_usuario, upsert_episodes, NewMediaItem};
use mc_server::{build_app, build_state};
use serde_json::json;
use std::path::Path;
use tempfile::tempdir;
use tower::ServiceExt;

async fn body_string(body: Body) -> String {
    let bytes = body.collect().await.unwrap().to_bytes();
    String::from_utf8_lossy(&bytes).to_string()
}

fn temp_state(db_copy_from: Option<&Path>) -> (tempfile::TempDir, mc_server::AppState) {
    let tmp = tempdir().unwrap();
    let db_path = tmp.path().join("media.db");
    if let Some(src) = db_copy_from {
        if src.exists() {
            std::fs::copy(src, &db_path).unwrap();
        }
    }
    let settings = AppSettings {
        db_path: db_path.to_string_lossy().to_string(),
        data_dir: tmp.path().to_path_buf(),
        backups_dir: tmp.path().join("backups"),
        enable_scheduler: false,
        ..Default::default()
    };
    let state = build_state(settings, BootstrapConfig::default()).unwrap();
    (tmp, state)
}

#[tokio::test]
async fn health_csp_host_csrf_and_cover_traversal() {
    let (_tmp, state) = temp_state(None);
    state
        .db
        .with_conn(|c| {
            let _ = create_usuario(c, "Tester", None)?;
            Ok(())
        })
        .unwrap();
    let app = build_app(state).await;

    // 1. /salud
    let resp = app
        .clone()
        .oneshot(Request::get("/salud").body(Body::empty()).unwrap())
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
    let csp = resp
        .headers()
        .get(header::CONTENT_SECURITY_POLICY)
        .unwrap()
        .to_str()
        .unwrap();
    assert!(csp.contains("script-src 'self'"));
    assert!(!csp.contains("script-src 'self' 'unsafe-inline'"));

    // 2. HostPermitido blocks malicious host
    let resp = app
        .clone()
        .oneshot(
            Request::get("/")
                .header(header::HOST, "evil.attacker.example")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::BAD_REQUEST);

    // 3. CSRF blocks cross-site and missing headers
    let resp = app
        .clone()
        .oneshot(
            Request::post("/agregar")
                .header("sec-fetch-site", "cross-site")
                .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
                .body(Body::from("title=Test"))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::FORBIDDEN);

    let resp = app
        .clone()
        .oneshot(
            Request::post("/agregar")
                .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
                .body(Body::from("title=Test"))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::FORBIDDEN);

    // 4. /covers path traversal blocked
    let resp = app
        .clone()
        .oneshot(
            Request::get("/covers/..%2F..%2Fetc%2Fpasswd")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn all_screens_htmx_microactions_undo_lists_ical_webhooks_and_sync() {
    let (_tmp, state) = temp_state(None);
    let (user_id, webhook_token, item_id, ep_id) = state
        .db
        .with_conn(|c| {
            let u = create_usuario(c, "Pablo", None)?;
            let it = create_item(
                c,
                u.id,
                &NewMediaItem {
                    media_type: Some(MediaType::Serie),
                    title: "Severance".to_string(),
                    year: Some(2022),
                    creator: Some("Dan Erickson".to_string()),
                    status: Some(MediaStatus::EnProgreso),
                    saga: Some("Lumon Saga".to_string()),
                    generos: vec!["Sci-Fi".to_string(), "Thriller".to_string()],
                    tags: vec!["oficina".to_string()],
                    ..Default::default()
                },
            )?;
            upsert_episodes(
                c,
                it.id,
                &[mc_core::models::EpisodeData {
                    season_number: 1,
                    episode_number: 1,
                    name: Some("Good News About Hell".to_string()),
                    overview: "Un misterio".to_string(),
                    air_date: Some("2022-02-18".to_string()),
                    runtime_minutes: Some(57),
                    audio_url: None,
                }],
            )?;
            let eps = mc_core::repo::list_episodes(c, it.id)?;
            Ok((u.id, u.webhook_token.unwrap_or_default(), it.id, eps[0].id))
        })
        .unwrap();

    let app = build_app(state).await;

    // Render all screens (200 OK)
    let paths = vec![
        "/".to_string(),
        "/catalogo".to_string(),
        "/catalogo?vista=tabla".to_string(),
        "/catalogo?vista=lista".to_string(),
        format!("/item/{item_id}"),
        "/listas".to_string(),
        "/sagas".to_string(),
        "/persona?nombre=Dan".to_string(),
        "/actividad".to_string(),
        "/calendario".to_string(),
        "/estadisticas".to_string(),
        "/estadisticas/wrapped".to_string(),
        "/importar".to_string(),
        "/generos".to_string(),
        "/herramientas/duplicados".to_string(),
        "/ajustes".to_string(),
        "/estado".to_string(),
        "/cuentas".to_string(),
        "/bienvenida".to_string(),
        "/manual".to_string(),
        "/paleta?q=Severance".to_string(),
    ];
    for p in paths {
        let resp = app
            .clone()
            .oneshot(Request::get(&p).body(Body::empty()).unwrap())
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::OK, "Falló ruta {p}");
        let html = body_string(resp.into_body()).await;
        assert!(!html.is_empty(), "HTML vacío en {p}");
    }

    // Create item manually via POST /agregar (same-origin CSRF)
    let resp = app
        .clone()
        .oneshot(
            Request::post("/agregar")
                .header("sec-fetch-site", "same-origin")
                .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
                .body(Body::from(
                    "title=Dune&media_type=pelicula&status=pendiente&year=2021",
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::SEE_OTHER);

    // HTMX micro-actions: estado (returns undo header), nota, favorito, episodio toggle
    let resp = app
        .clone()
        .oneshot(
            Request::post(format!("/item/{item_id}/estado"))
                .header("sec-fetch-site", "same-origin")
                .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
                .body(Body::from("status=en_pausa"))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
    let hx_trigger = resp
        .headers()
        .get("HX-Trigger")
        .unwrap()
        .to_str()
        .unwrap()
        .to_string();
    let trig_json: serde_json::Value = serde_json::from_str(&hx_trigger).unwrap();
    let undo_url = trig_json["showToast"]["undoUrl"].as_str().unwrap();

    // Undo action
    let resp = app
        .clone()
        .oneshot(
            Request::post(undo_url)
                .header("sec-fetch-site", "same-origin")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::OK);

    // Nota & favorito & episodio toggle
    let resp = app
        .clone()
        .oneshot(
            Request::post(format!("/item/{item_id}/nota"))
                .header("sec-fetch-site", "same-origin")
                .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
                .body(Body::from("rating=4.5"))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::OK);

    let resp = app
        .clone()
        .oneshot(
            Request::post(format!("/item/{item_id}/favorito"))
                .header("sec-fetch-site", "same-origin")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::OK);

    let resp = app
        .clone()
        .oneshot(
            Request::post(format!("/item/{item_id}/episodio/{ep_id}/toggle"))
                .header("sec-fetch-site", "same-origin")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::OK);

    // Bulk action
    let resp = app
        .clone()
        .oneshot(
            Request::post("/catalogo/lote")
                .header("sec-fetch-site", "same-origin")
                .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
                .body(Body::from(format!("ids={item_id}&action=favorito")))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::SEE_OTHER);

    // iCal feed
    let resp = app
        .clone()
        .oneshot(
            Request::get(format!("/ical/{webhook_token}.ics"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
    let ics = body_string(resp.into_body()).await;
    assert!(ics.contains("BEGIN:VCALENDAR"));

    // Jellyfin webhook (exempt from CSRF, token auth)
    let jf = json!({
        "NotificationType": "PlaybackStop",
        "ItemType": "Movie",
        "Name": "Dune",
        "PlaybackPositionTicks": 950,
        "RunTimeTicks": 1000
    });
    let resp = app
        .clone()
        .oneshot(
            Request::post(format!("/webhooks/jellyfin/{webhook_token}"))
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(jf.to_string()))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::OK);

    // Sync delta API (Bearer token)
    let resp = app
        .clone()
        .oneshot(
            Request::get("/api/sync/delta")
                .header(header::AUTHORIZATION, format!("Bearer {webhook_token}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
    let delta_body = body_string(resp.into_body()).await;
    assert!(delta_body.contains("Severance"));

    assert!(user_id > 0);
}

#[tokio::test]
async fn auto_login_on_prod_db_snapshot() {
    let prod = Path::new("/home/pablors/.gemini/antigravity-cli/scratch/prod-snapshot/media-prod-copy.db");
    if !prod.exists() {
        return;
    }
    let (_tmp, state) = temp_state(Some(prod));
    let app = build_app(state).await;

    let resp = app
        .clone()
        .oneshot(Request::get("/").body(Body::empty()).unwrap())
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
    let html = body_string(resp.into_body()).await;
    assert!(html.contains("Pablo"));

    let resp = app
        .oneshot(Request::get("/catalogo").body(Body::empty()).unwrap())
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
}
