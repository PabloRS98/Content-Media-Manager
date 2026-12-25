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
    let prod =
        Path::new("/home/pablors/.gemini/antigravity-cli/scratch/prod-snapshot/media-prod-copy.db");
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

#[tokio::test]
async fn block4_genre_isolation_by_account() {
    let (_tmp, state) = temp_state(None);
    let (ua, ub, drama_id) = state
        .db
        .with_conn(|c| {
            let ua = mc_core::repo::create_usuario(c, "Alice", None)?;
            let ub = mc_core::repo::create_usuario(c, "Bob", None)?;
            mc_core::repo::create_item(
                c,
                ua.id,
                &NewMediaItem {
                    media_type: Some(MediaType::Pelicula),
                    title: "Movie A".to_string(),
                    generos: vec!["Drama".to_string()],
                    ..Default::default()
                },
            )?;
            mc_core::repo::create_item(
                c,
                ub.id,
                &NewMediaItem {
                    media_type: Some(MediaType::Pelicula),
                    title: "Movie B".to_string(),
                    generos: vec!["Drama".to_string()],
                    ..Default::default()
                },
            )?;
            let gid: i64 =
                c.query_row("SELECT id FROM generos WHERE nombre = 'Drama'", [], |r| {
                    r.get(0)
                })?;
            Ok((ua, ub, gid))
        })
        .unwrap();

    let tok_a =
        mc_core::auth::sign_session(ua.id, ua.sesion_version, &state.session_secret).unwrap();
    let app = build_app(state.clone()).await;

    let resp = app
        .oneshot(
            Request::post("/generos/renombrar")
                .header("sec-fetch-site", "same-origin")
                .header(header::COOKIE, format!("media_catalog_sesion={tok_a}"))
                .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
                .body(Body::from(format!(
                    "genero_id={drama_id}&nuevo_nombre=Drama+A"
                )))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::SEE_OTHER);

    // Alice tiene "Drama A"; Bob conserva "Drama" intacto
    let (alice_g, bob_g) = state
        .db
        .with_conn(|c| {
            let ag: String = c.query_row(
                "SELECT g.nombre FROM media_items m JOIN media_item_generos mig ON mig.media_item_id = m.id JOIN generos g ON g.id = mig.genero_id WHERE m.usuario_id = ?1",
                rusqlite::params![ua.id],
                |r| r.get(0),
            )?;
            let bg: String = c.query_row(
                "SELECT g.nombre FROM media_items m JOIN media_item_generos mig ON mig.media_item_id = m.id JOIN generos g ON g.id = mig.genero_id WHERE m.usuario_id = ?1",
                rusqlite::params![ub.id],
                |r| r.get(0),
            )?;
            Ok((ag, bg))
        })
        .unwrap();
    assert_eq!(alice_g, "Drama A");
    assert_eq!(bob_g, "Drama");
}

#[tokio::test]
async fn block4_delete_item_and_undo_restores_it() {
    let (_tmp, state) = temp_state(None);
    let item_id = state
        .db
        .with_conn(|c| {
            let u = mc_core::repo::create_usuario(c, "Tester", None)?;
            let it = mc_core::repo::create_item(
                c,
                u.id,
                &NewMediaItem {
                    media_type: Some(MediaType::Libro),
                    title: "El Imperio Final".to_string(),
                    creator: Some("Brandon Sanderson".to_string()),
                    ..Default::default()
                },
            )?;
            Ok(it.id)
        })
        .unwrap();

    let app = build_app(state.clone()).await;
    let resp = app
        .clone()
        .oneshot(
            Request::post(format!("/item/{item_id}/eliminar"))
                .header("sec-fetch-site", "same-origin")
                .header("hx-request", "true")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
    let hx = resp
        .headers()
        .get("hx-trigger")
        .unwrap()
        .to_str()
        .unwrap()
        .to_string();
    assert!(hx.contains("/deshacer/"));
    let parsed: serde_json::Value = serde_json::from_str(&hx).unwrap();
    let undo_url = parsed["showToast"]["undoUrl"].as_str().unwrap().to_string();

    // Verify deleted
    let count_after_del: i64 = state
        .db
        .with_conn(|c| Ok(c.query_row("SELECT COUNT(*) FROM media_items", [], |r| r.get(0))?))
        .unwrap();
    assert_eq!(count_after_del, 0);

    // Undo
    let resp = app
        .oneshot(
            Request::post(&undo_url)
                .header("sec-fetch-site", "same-origin")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::OK);

    let restored_title: String = state
        .db
        .with_conn(|c| Ok(c.query_row("SELECT title FROM media_items LIMIT 1", [], |r| r.get(0))?))
        .unwrap();
    assert_eq!(restored_title, "El Imperio Final");
}

#[tokio::test]
async fn block4_calendar_month_grid_and_navigation() {
    let (_tmp, state) = temp_state(None);
    state
        .db
        .with_conn(|c| {
            let u = mc_core::repo::create_usuario(c, "Tester", None)?;
            mc_core::repo::create_item(
                c,
                u.id,
                &NewMediaItem {
                    media_type: Some(MediaType::Pelicula),
                    title: "Estreno Navideño".to_string(),
                    release_date: Some("2026-12-25".to_string()),
                    ..Default::default()
                },
            )?;
            Ok(())
        })
        .unwrap();

    let app = build_app(state).await;
    let resp = app
        .oneshot(
            Request::get("/calendario?vista=mes&ym=2026-12")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
    let html = body_string(resp.into_body()).await;
    assert!(html.contains("mc-cal-grid"));
    assert!(html.contains("Diciembre 2026"));
    assert!(html.contains("ym=2026-11"));
    assert!(html.contains("ym=2027-01"));
    assert!(html.contains("Estreno Navideño"));
}

#[tokio::test]
async fn block4_login_rate_limiter_and_password_change() {
    let (_tmp, state) = temp_state(None);
    let user = state
        .db
        .with_conn(|c| {
            let pw = mc_core::auth::hash_password("secret1234")?;
            mc_core::repo::create_usuario(c, "Protected", Some(&pw))
        })
        .unwrap();

    let app = build_app(state.clone()).await;
    // 5 fallos libres -> 401
    for _ in 0..5 {
        let resp = app
            .clone()
            .oneshot(
                Request::post("/cuentas/entrar")
                    .header("sec-fetch-site", "same-origin")
                    .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
                    .body(Body::from(format!("usuario_id={}&password=wrong", user.id)))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::UNAUTHORIZED);
    }
    // 6º fallo activa bloqueo
    let resp = app
        .clone()
        .oneshot(
            Request::post("/cuentas/entrar")
                .header("sec-fetch-site", "same-origin")
                .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
                .body(Body::from(format!("usuario_id={}&password=wrong", user.id)))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::UNAUTHORIZED);

    let resp = app
        .clone()
        .oneshot(
            Request::post("/cuentas/entrar")
                .header("sec-fetch-site", "same-origin")
                .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
                .body(Body::from(format!("usuario_id={}&password=wrong", user.id)))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::TOO_MANY_REQUESTS);

    // Cambio de contraseña incrementa sesion_version
    let tok =
        mc_core::auth::sign_session(user.id, user.sesion_version, &state.session_secret).unwrap();
    let resp = app
        .oneshot(
            Request::post("/ajustes/password")
                .header("sec-fetch-site", "same-origin")
                .header(header::COOKIE, format!("media_catalog_sesion={tok}"))
                .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
                .body(Body::from("actual=secret1234&nueva=newsecret5678"))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::SEE_OTHER);

    let updated_ver: i64 = state
        .db
        .with_conn(|c| {
            Ok(c.query_row(
                "SELECT sesion_version FROM usuarios WHERE id = ?1",
                rusqlite::params![user.id],
                |r| r.get(0),
            )?)
        })
        .unwrap();
    assert_eq!(updated_ver, user.sesion_version + 1);
}

#[tokio::test]
async fn block4_episode_note_and_season_status_recalc() {
    let (_tmp, state) = temp_state(None);
    let (item_id, ep_id) = state
        .db
        .with_conn(|c| {
            let u = mc_core::repo::create_usuario(c, "Tester", None)?;
            let it = mc_core::repo::create_item(
                c,
                u.id,
                &NewMediaItem {
                    media_type: Some(MediaType::Serie),
                    title: "Andor".to_string(),
                    status: Some(MediaStatus::Pendiente),
                    ..Default::default()
                },
            )?;
            c.execute(
                "UPDATE media_items SET airing_status = 'ended' WHERE id = ?1",
                rusqlite::params![it.id],
            )?;
            mc_core::repo::upsert_episodes(
                c,
                it.id,
                &[mc_core::models::EpisodeData {
                    season_number: 1,
                    episode_number: 1,
                    name: Some("Kassa".to_string()),
                    overview: String::new(),
                    air_date: Some("2022-09-21".to_string()),
                    runtime_minutes: None,
                    audio_url: None,
                }],
            )?;
            let eps = mc_core::repo::list_episodes(c, it.id)?;
            Ok((it.id, eps[0].id))
        })
        .unwrap();

    let app = build_app(state.clone()).await;

    // Guardar nota/timestamp en episodio
    let resp = app
        .clone()
        .oneshot(
            Request::post(format!("/item/{item_id}/episodio/{ep_id}/nota"))
                .header("sec-fetch-site", "same-origin")
                .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
                .body(Body::from("rating=92&notes=14%3A20+%E2%80%94+idea+clave"))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
    let html = body_string(resp.into_body()).await;
    assert!(html.contains("14:20"));

    // Marcar temporada 1 recalcula estado a completado (serie ended)
    let resp = app
        .oneshot(
            Request::post(format!("/item/{item_id}/temporada/1/marcar"))
                .header("sec-fetch-site", "same-origin")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::SEE_OTHER);

    let st: String = state
        .db
        .with_conn(|c| {
            Ok(c.query_row(
                "SELECT status FROM media_items WHERE id = ?1",
                rusqlite::params![item_id],
                |r| r.get(0),
            )?)
        })
        .unwrap();
    assert_eq!(st, "completado");
}

#[tokio::test]
async fn block4_palette_external_button_clean_static_url_and_steam_route() {
    let (_tmp, state) = temp_state(None);
    state
        .db
        .with_conn(|c| {
            mc_core::repo::create_usuario(c, "Tester", None)?;
            Ok(())
        })
        .unwrap();

    let app = build_app(state).await;

    // static_url no debe escapar '/' como &#x2f;
    let resp = app
        .clone()
        .oneshot(Request::get("/").body(Body::empty()).unwrap())
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
    let home_html = body_string(resp.into_body()).await;
    assert!(home_html.contains("/static/css/style.css"));
    assert!(!home_html.contains("&#x2f;static"));

    // Paleta local incluye botón para buscar en fuentes externas
    let resp = app
        .clone()
        .oneshot(
            Request::get("/paleta?q=Dune&mode=local")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
    let pal_html = body_string(resp.into_body()).await;
    assert!(pal_html.contains("mode=externo"));
    assert!(pal_html.contains("fuentes externas"));

    // POST /importar/steam sin claves devuelve error amigable
    let resp = app
        .oneshot(
            Request::post("/importar/steam")
                .header("sec-fetch-site", "same-origin")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
    let steam_html = body_string(resp.into_body()).await;
    assert!(steam_html.contains("STEAM_API_KEY"));
}

#[tokio::test]
async fn block5_onboarding_media_visibility_and_theme_popover_up() {
    let (_tmp, state) = temp_state(None);
    state
        .db
        .with_conn(|c| {
            let u = mc_core::repo::create_usuario(c, "Tester", None)?;
            mc_core::repo::create_item(
                c,
                u.id,
                &mc_core::repo::NewMediaItem {
                    media_type: Some(MediaType::Libro),
                    title: "El Quijote".to_string(),
                    ..Default::default()
                },
            )?;
            mc_core::repo::create_item(
                c,
                u.id,
                &mc_core::repo::NewMediaItem {
                    media_type: Some(MediaType::Serie),
                    title: "Severance".to_string(),
                    ..Default::default()
                },
            )?;
            Ok(())
        })
        .unwrap();

    let app = build_app(state).await;

    // 1. GET / muestra el aviso de guía rápida y el menú Tema hacia arriba
    let resp = app
        .clone()
        .oneshot(Request::get("/").body(Body::empty()).unwrap())
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
    let home_html = body_string(resp.into_body()).await;
    assert!(home_html.contains("Guía rápida de Media Catalog"));
    assert!(home_html.contains("mc-popover-menu left up"));

    // 2. POST /bienvenida dejando solo Libros y Películas
    let resp = app
        .clone()
        .oneshot(
            Request::post("/bienvenida")
                .header("sec-fetch-site", "same-origin")
                .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
                .body(Body::from(
                    "medios_present=1&media_libro=1&media_pelicula=1&idioma=es&tema=nordic-slate&escala_nota=stars_5&accion=seguir",
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::SEE_OTHER);

    // 3. GET / ya no muestra el aviso de guía rápida
    let resp = app
        .clone()
        .oneshot(Request::get("/").body(Body::empty()).unwrap())
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
    let home_after = body_string(resp.into_body()).await;
    assert!(!home_after.contains("Guía rápida de Media Catalog"));

    // 4. GET /catalogo muestra El Quijote pero oculta Severance (sin borrarla)
    let resp = app
        .clone()
        .oneshot(Request::get("/catalogo").body(Body::empty()).unwrap())
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
    let cat_html = body_string(resp.into_body()).await;
    assert!(cat_html.contains("El Quijote"));
    assert!(!cat_html.contains("Severance"));

    // 5. POST /ajustes/medios reactivando Series y cambiando color de Películas a verde (#22c55e)
    let resp = app
        .clone()
        .oneshot(
            Request::post("/ajustes/medios")
                .header("sec-fetch-site", "same-origin")
                .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
                .body(Body::from(
                    "media_libro=1&media_pelicula=1&media_serie=1&color_pelicula=%2322c55e",
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::SEE_OTHER);

    let resp = app
        .clone()
        .oneshot(Request::get("/catalogo").body(Body::empty()).unwrap())
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
    let cat_restored = body_string(resp.into_body()).await;
    assert!(cat_restored.contains("El Quijote"));
    assert!(cat_restored.contains("Severance"));
    assert!(cat_restored.contains("--c-pelicula:#22c55e;"));

    // 6. Restaurar colores por defecto limpia la variable inline
    let resp = app
        .clone()
        .oneshot(
            Request::post("/ajustes/medios")
                .header("sec-fetch-site", "same-origin")
                .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
                .body(Body::from(
                    "media_libro=1&media_pelicula=1&media_serie=1&reset_colors=1",
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::SEE_OTHER);

    let resp = app
        .oneshot(Request::get("/catalogo").body(Body::empty()).unwrap())
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
    let cat_reset = body_string(resp.into_body()).await;
    assert!(!cat_reset.contains("--c-pelicula:#22c55e;"));
}

#[tokio::test]
async fn cover_job_status_endpoint_returns_container() {
    let (_tmp, state) = temp_state(None);
    let app = build_app(state).await;
    let resp = app
        .oneshot(
            Request::get("/catalogo/completar-portadas/estado")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
    let html = body_string(resp.into_body()).await;
    assert!(html.contains("mc-cover-job"));
}
