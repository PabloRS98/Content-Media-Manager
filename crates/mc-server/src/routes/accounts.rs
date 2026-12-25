use axum::{
    extract::{Extension, State},
    http::{header, HeaderValue, StatusCode},
    response::{IntoResponse, Redirect, Response},
    Form, Json,
};
use mc_core::auth::{hash_password, sign_session, verify_password};
use mc_core::config::{
    detect_provider_from_key_or_url, provider_assistant_catalog, set_setting_kv,
    BootstrapConfig, ConnectionMode,
};
use mc_core::models::EscalaNota;
use mc_core::repo::{create_usuario, list_usuarios};
use serde::Deserialize;
use serde_json::json;
use std::collections::HashMap;
use std::path::PathBuf;
use std::str::FromStr;
use uuid::Uuid;

use crate::middleware::{
    build_session_cookie, clear_session_cookie, require_user_or_redirect, CurrentUser,
};
use crate::templates::base_context;
use crate::AppState;

pub async fn cuentas_get(
    State(state): State<AppState>,
    Extension(CurrentUser(user_opt)): Extension<CurrentUser>,
) -> Response {
    let all_users = state.db.with_conn(list_usuarios).unwrap_or_default();
    let mut ctx = base_context(user_opt.as_ref(), &all_users, "cuentas", "Cuentas");
    ctx.insert("error_msg".into(), json!(null));
    state.render("cuentas.html", serde_json::Value::Object(ctx))
}

#[derive(Deserialize)]
pub struct CreateCuentaForm {
    pub nombre: String,
    pub password: Option<String>,
}

pub async fn cuentas_create(
    State(state): State<AppState>,
    Form(form): Form<CreateCuentaForm>,
) -> Response {
    let pw_opt = form
        .password
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let hash = match pw_opt {
        Some(p) => match hash_password(p) {
            Ok(h) => Some(h),
            Err(e) => return (StatusCode::BAD_REQUEST, format!("Error: {e}")).into_response(),
        },
        None => None,
    };
    let created = match state
        .db
        .with_conn(|c| create_usuario(c, &form.nombre, hash.as_deref()))
    {
        Ok(u) => u,
        Err(e) => return (StatusCode::BAD_REQUEST, format!("Error: {e}")).into_response(),
    };
    let cfg = state.settings_snapshot();
    let mut resp = Redirect::to("/").into_response();
    if let Ok(tok) = sign_session(created.id, created.sesion_version, &state.session_secret) {
        if let Ok(hv) = HeaderValue::from_str(&build_session_cookie(&tok, cfg.secure_cookies)) {
            resp.headers_mut().append(header::SET_COOKIE, hv);
        }
    }
    resp
}

#[derive(Deserialize)]
pub struct LoginForm {
    pub usuario_id: i64,
    pub password: Option<String>,
}

pub async fn cuentas_login(
    State(state): State<AppState>,
    Form(form): Form<LoginForm>,
) -> Response {
    let user_opt = state
        .db
        .with_conn(|c| mc_core::repo::get_usuario(c, form.usuario_id))
        .ok()
        .flatten();
    let Some(user) = user_opt else {
        return Redirect::to("/cuentas").into_response();
    };
    if user.has_password {
        let pw = form.password.unwrap_or_default();
        if !verify_password(&pw, user.password_hash.as_deref()) {
            let all_users = state.db.with_conn(list_usuarios).unwrap_or_default();
            let mut ctx = base_context(None, &all_users, "cuentas", "Cuentas");
            ctx.insert("error_msg".into(), json!("Contraseña incorrecta"));
            return state.render("cuentas.html", serde_json::Value::Object(ctx));
        }
    }
    let cfg = state.settings_snapshot();
    let mut resp = Redirect::to("/").into_response();
    if let Ok(tok) = sign_session(user.id, user.sesion_version, &state.session_secret) {
        if let Ok(hv) = HeaderValue::from_str(&build_session_cookie(&tok, cfg.secure_cookies)) {
            resp.headers_mut().append(header::SET_COOKIE, hv);
        }
    }
    resp
}

pub async fn cuentas_logout(State(state): State<AppState>) -> Response {
    let cfg = state.settings_snapshot();
    let mut resp = Redirect::to("/cuentas").into_response();
    if let Ok(hv) = HeaderValue::from_str(&clear_session_cookie(cfg.secure_cookies)) {
        resp.headers_mut().append(header::SET_COOKIE, hv);
    }
    resp
}

pub async fn ajustes_get(
    State(state): State<AppState>,
    Extension(CurrentUser(user_opt)): Extension<CurrentUser>,
) -> Response {
    let user = match require_user_or_redirect(&user_opt) {
        Ok(u) => u,
        Err(resp) => return resp,
    };
    let all_users = state.db.with_conn(list_usuarios).unwrap_or_default();
    let cfg = state.settings_snapshot();
    let bs = state.bootstrap_snapshot();
    let catalog = provider_assistant_catalog();

    let key_status = json!({
        "TMDB_API_KEY": !cfg.tmdb_api_key.is_empty(),
        "RAWG_API_KEY": !cfg.rawg_api_key.is_empty(),
        "IGDB_CLIENT_ID": !cfg.igdb_client_id.is_empty(),
        "IGDB_CLIENT_SECRET": !cfg.igdb_client_secret.is_empty(),
        "GOOGLE_BOOKS_API_KEY": !cfg.google_books_api_key.is_empty(),
        "STEAM_API_KEY": !cfg.steam_api_key.is_empty(),
        "STEAM_ID": !cfg.steam_id.is_empty(),
        "RETROACHIEVEMENTS_USER": !cfg.retroachievements_user.is_empty(),
        "RETROACHIEVEMENTS_KEY": !cfg.retroachievements_key.is_empty(),
        "TELEGRAM_BOT_TOKEN": !cfg.telegram_bot_token.is_empty(),
        "TELEGRAM_CHAT_ID": !cfg.telegram_chat_id.is_empty(),
        "TRAKT_CLIENT_ID": !cfg.trakt_client_id.is_empty(),
        "TRAKT_CLIENT_SECRET": !cfg.trakt_client_secret.is_empty(),
        "TRAKT_ACCESS_TOKEN": !cfg.trakt_access_token.is_empty(),
    });

    let mut ctx = base_context(Some(user), &all_users, "ajustes", "Ajustes");
    ctx.insert("providers".into(), json!(catalog));
    ctx.insert("key_status".into(), key_status);
    ctx.insert("bootstrap".into(), json!(bs));
    ctx.insert("tmdb_language".into(), json!(cfg.tmdb_language));
    ctx.insert("timezone".into(), json!(cfg.timezone));
    state.render("ajustes.html", serde_json::Value::Object(ctx))
}

#[derive(Deserialize)]
pub struct PerfilForm {
    pub nombre: Option<String>,
    pub idioma_preferido: Option<String>,
    pub escala_nota: Option<String>,
    pub tema: Option<String>,
    pub compartir_actividad_casa: Option<String>,
    pub anti_spoiler_episodios: Option<String>,
    pub telegram_chat_id: Option<String>,
}

pub async fn ajustes_perfil(
    State(state): State<AppState>,
    Extension(CurrentUser(user_opt)): Extension<CurrentUser>,
    Form(form): Form<PerfilForm>,
) -> Response {
    let user = match require_user_or_redirect(&user_opt) {
        Ok(u) => u,
        Err(resp) => return resp,
    };
    let nombre = form
        .nombre
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(&user.nombre);
    let idioma = form
        .idioma_preferido
        .as_deref()
        .unwrap_or(&user.idioma_preferido);
    let escala = form
        .escala_nota
        .as_deref()
        .and_then(|s| EscalaNota::from_str(s).ok())
        .unwrap_or(user.escala_nota);
    let tema = form.tema.as_deref().unwrap_or(&user.tema);
    let compartir = matches!(
        form.compartir_actividad_casa.as_deref(),
        Some("1") | Some("on") | Some("true")
    );
    let anti_sp = matches!(
        form.anti_spoiler_episodios.as_deref(),
        Some("1") | Some("on") | Some("true")
    );
    let tg = form
        .telegram_chat_id
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty());

    let _ = state.db.with_conn(|c| {
        c.execute(
            "UPDATE usuarios SET nombre = ?1, idioma_preferido = ?2, escala_nota = ?3, tema = ?4,
             compartir_actividad_casa = ?5, anti_spoiler_episodios = ?6, telegram_chat_id = ?7
             WHERE id = ?8",
            rusqlite::params![
                nombre,
                idioma,
                escala.as_str(),
                tema,
                if compartir { 1 } else { 0 },
                if anti_sp { 1 } else { 0 },
                tg,
                user.id
            ],
        )?;
        Ok(())
    });
    Redirect::to("/ajustes").into_response()
}

#[derive(Deserialize)]
pub struct TemaForm {
    pub tema: String,
}

pub async fn ajustes_tema(
    State(state): State<AppState>,
    Extension(CurrentUser(user_opt)): Extension<CurrentUser>,
    Form(form): Form<TemaForm>,
) -> Response {
    if let Some(user) = user_opt {
        let allowed = [
            "vintage-dark",
            "vintage-light",
            "oled-black",
            "nordic-slate",
            "clean-light",
        ];
        if allowed.contains(&form.tema.as_str()) {
            let _ = state.db.with_conn(|c| {
                c.execute(
                    "UPDATE usuarios SET tema = ?1 WHERE id = ?2",
                    rusqlite::params![form.tema, user.id],
                )?;
                Ok(())
            });
        }
    }
    (StatusCode::OK, "ok").into_response()
}

pub async fn ajustes_claves(
    State(state): State<AppState>,
    Extension(CurrentUser(user_opt)): Extension<CurrentUser>,
    Form(form): Form<HashMap<String, String>>,
) -> Response {
    let _user = match require_user_or_redirect(&user_opt) {
        Ok(u) => u,
        Err(resp) => return resp,
    };
    let allowed = [
        "TMDB_API_KEY",
        "TMDB_LANGUAGE",
        "RAWG_API_KEY",
        "IGDB_CLIENT_ID",
        "IGDB_CLIENT_SECRET",
        "GOOGLE_BOOKS_API_KEY",
        "STEAM_API_KEY",
        "STEAM_ID",
        "RETROACHIEVEMENTS_USER",
        "RETROACHIEVEMENTS_KEY",
        "TELEGRAM_BOT_TOKEN",
        "TELEGRAM_CHAT_ID",
        "TRAKT_CLIENT_ID",
        "TRAKT_CLIENT_SECRET",
        "TRAKT_ACCESS_TOKEN",
        "TIMEZONE",
    ];
    let _ = state.db.with_conn(|c| {
        for (k, v) in &form {
            if allowed.contains(&k.as_str()) && !v.trim().is_empty() {
                set_setting_kv(c, k, v.trim())?;
            }
        }
        Ok(())
    });
    let mut cfg = state.settings_snapshot();
    let _ = state.db.with_conn(|c| cfg.apply_kv_overrides(c));
    state.update_settings(cfg);
    Redirect::to("/ajustes").into_response()
}

#[derive(Deserialize)]
pub struct TestKeyForm {
    pub provider: String,
    pub value: Option<String>,
}

pub async fn ajustes_claves_probar(
    State(state): State<AppState>,
    Extension(CurrentUser(user_opt)): Extension<CurrentUser>,
    Form(form): Form<TestKeyForm>,
) -> Response {
    let _user = match require_user_or_redirect(&user_opt) {
        Ok(u) => u,
        Err(resp) => return resp,
    };
    let cfg = state.settings_snapshot();
    let val = form.value.unwrap_or_default().trim().to_string();
    let ok_msg = match form.provider.as_str() {
        "tmdb" => {
            let key = if val.is_empty() { &cfg.tmdb_api_key } else { &val };
            mc_core::providers::tmdb::test_connection(key)
                .await
                .map(|_| "TMDB conectado correctamente")
        }
        "rawg" => {
            let key = if val.is_empty() { &cfg.rawg_api_key } else { &val };
            mc_core::providers::igdb_rawg::rawg_test_connection(key)
                .await
                .map(|_| "RAWG conectado correctamente")
        }
        "telegram" => {
            let tok = if val.is_empty() {
                &cfg.telegram_bot_token
            } else {
                &val
            };
            mc_core::providers::telegram::test_connection(tok)
                .await
                .map(|_| "Telegram Bot verificado")
        }
        _ => Ok("Proveedor guardado"),
    };
    match ok_msg {
        Ok(msg) => (StatusCode::OK, Json(json!({ "ok": true, "message": msg }))).into_response(),
        Err(e) => (
            StatusCode::BAD_REQUEST,
            Json(json!({ "ok": false, "message": e.to_string() })),
        )
            .into_response(),
    }
}

#[derive(Deserialize)]
pub struct DetectKeyForm {
    pub input: String,
}

pub async fn ajustes_claves_detectar(Form(form): Form<DetectKeyForm>) -> Response {
    let detected = detect_provider_from_key_or_url(&form.input);
    Json(json!({ "provider": detected })).into_response()
}

#[derive(Deserialize)]
pub struct BootstrapForm {
    pub data_dir: Option<String>,
    pub backups_dir: Option<String>,
    pub mode: Option<String>,
    pub remote_url: Option<String>,
    pub sync_token: Option<String>,
}

pub async fn ajustes_bootstrap(
    State(state): State<AppState>,
    Extension(CurrentUser(user_opt)): Extension<CurrentUser>,
    Form(form): Form<BootstrapForm>,
) -> Response {
    let _user = match require_user_or_redirect(&user_opt) {
        Ok(u) => u,
        Err(resp) => return resp,
    };
    let mut bs = state.bootstrap_snapshot();
    if let Some(d) = form.data_dir.filter(|s| !s.trim().is_empty()) {
        bs.data_dir = PathBuf::from(d.trim());
    }
    if let Some(b) = form.backups_dir.filter(|s| !s.trim().is_empty()) {
        bs.backups_dir = PathBuf::from(b.trim());
    }
    bs.connection_mode = match form.mode.as_deref() {
        Some("remote_docker") => ConnectionMode::RemoteDocker {
            url: form.remote_url.unwrap_or_default(),
        },
        Some("sync_docker") => ConnectionMode::SyncDocker {
            url: form.remote_url.unwrap_or_default(),
            token: form.sync_token.unwrap_or_default(),
        },
        _ => ConnectionMode::Local,
    };
    let _ = bs.save_to(BootstrapConfig::default_path());
    state.update_bootstrap(bs);
    Redirect::to("/ajustes").into_response()
}

pub async fn ajustes_regen_token(
    State(state): State<AppState>,
    Extension(CurrentUser(user_opt)): Extension<CurrentUser>,
) -> Response {
    let user = match require_user_or_redirect(&user_opt) {
        Ok(u) => u,
        Err(resp) => return resp,
    };
    let token = Uuid::new_v4().simple().to_string();
    let _ = state.db.with_conn(|c| {
        c.execute(
            "UPDATE usuarios SET webhook_token = ?1 WHERE id = ?2",
            rusqlite::params![token, user.id],
        )?;
        Ok(())
    });
    Redirect::to("/ajustes").into_response()
}

pub async fn ajustes_eliminar_cuenta(
    State(state): State<AppState>,
    Extension(CurrentUser(user_opt)): Extension<CurrentUser>,
) -> Response {
    let user = match require_user_or_redirect(&user_opt) {
        Ok(u) => u,
        Err(resp) => return resp,
    };
    let _ = state.db.with_conn(|c| {
        c.execute(
            "DELETE FROM usuarios WHERE id = ?1",
            rusqlite::params![user.id],
        )?;
        Ok(())
    });
    let cfg = state.settings_snapshot();
    let mut resp = Redirect::to("/cuentas").into_response();
    if let Ok(hv) = HeaderValue::from_str(&clear_session_cookie(cfg.secure_cookies)) {
        resp.headers_mut().append(header::SET_COOKIE, hv);
    }
    resp
}
