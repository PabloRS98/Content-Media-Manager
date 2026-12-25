pub mod accounts;
pub mod activity;
pub mod api;
pub mod catalog;
pub mod home;
pub mod item;
pub mod lists;
pub mod tools;

use axum::{
    routing::{get, post},
    Router,
};

use crate::AppState;

pub fn router() -> Router<AppState> {
    Router::new()
        // Home & Discovery
        .route("/", get(home::index))
        .route(
            "/bienvenida",
            get(home::bienvenida_get).post(home::bienvenida_post),
        )
        .route("/bienvenida/omitir", post(home::bienvenida_omitir))
        .route("/paleta", get(home::paleta))
        .route("/tengo-tiempo", get(home::tengo_tiempo))
        .route("/sugerencia", get(home::sugerencia))
        .route("/descubrir", get(home::descubrir))
        .route("/duelo", get(home::duelo))
        // Catalog, Manual Add & Internal Graph
        .route("/catalogo", get(catalog::catalogo))
        .route("/catalogo/lote", post(catalog::catalogo_lote))
        .route(
            "/catalogo/completar-portadas",
            post(catalog::completar_portadas),
        )
        .route(
            "/catalogo/completar-portadas/estado",
            get(catalog::completar_portadas_estado),
        )
        .route("/manual", get(catalog::manual_get))
        .route("/agregar", post(catalog::agregar_post))
        .route("/persona", get(catalog::persona))
        .route("/sagas", get(catalog::sagas))
        // Item Detail & HTMX Micro-actions
        .route("/item/{id}", get(item::detail))
        .route("/item/{id}/editar", post(item::editar))
        .route("/item/{id}/eliminar", post(item::eliminar))
        .route("/item/{id}/estado", post(item::estado))
        .route("/item/{id}/nota", post(item::nota))
        .route("/item/{id}/favorito", post(item::favorito))
        .route("/item/{id}/progreso", post(item::progreso))
        .route(
            "/item/{id}/episodio/{ep_id}/toggle",
            post(item::episodio_toggle),
        )
        .route(
            "/item/{id}/episodio/{ep_id}/nota",
            post(item::episodio_nota),
        )
        .route("/item/{id}/marcar-hasta/{ep_id}", post(item::marcar_hasta))
        .route(
            "/item/{id}/temporada/{sn}/marcar",
            post(item::temporada_marcar),
        )
        .route("/item/{id}/temporada/{sn}/nota", post(item::temporada_nota))
        .route("/item/{id}/especiales", post(item::toggle_especiales))
        .route("/item/{id}/consumos", post(item::add_consumo_post))
        .route(
            "/item/{id}/consumos/{cid}/eliminar",
            post(item::delete_consumo_post),
        )
        .route("/item/{id}/citas", post(item::add_cita_post))
        .route(
            "/item/{id}/citas/{qid}/eliminar",
            post(item::delete_cita_post),
        )
        .route("/item/{id}/sesion", post(item::add_sesion_post))
        .route("/item/{id}/portada", post(item::upload_portada))
        .route(
            "/item/{id}/portadas-alternativas",
            get(item::portadas_alternativas),
        )
        .route("/item/{id}/portada-url", post(item::portada_url_post))
        .route("/item/{id}/recomendar", post(item::recomendar_casa))
        .route("/deshacer/{action_id}", post(item::deshacer))
        // Lists
        .route("/listas", get(lists::index).post(lists::create))
        .route("/listas/{id}", get(lists::detail))
        .route("/listas/{id}/eliminar", post(lists::delete))
        .route("/listas/{id}/agregar", post(lists::add_item))
        .route("/listas/{id}/quitar/{item_id}", post(lists::remove_item))
        .route("/listas/{id}/reordenar", post(lists::reorder))
        .route("/listas/{id}/visto-juntos", post(lists::watched_together))
        .route("/listas/{id}/{exportar}", get(lists::export))
        // Activity, Calendar & Stats
        .route("/actividad", get(activity::actividad))
        .route("/actividad/reto", post(activity::update_reto))
        .route("/calendario", get(activity::calendario))
        .route("/estadisticas", get(activity::estadisticas))
        .route("/estadisticas/wrapped", get(activity::wrapped))
        // Tools: Import, Export, Genres, Duplicates, Status
        .route("/importar", get(tools::importar_get))
        .route("/importar/steam", post(tools::importar_steam_post))
        .route(
            "/importar/steam/auto-sync",
            post(tools::importar_steam_auto_sync),
        )
        .route("/importar/{source}", post(tools::importar_post))
        .route("/exportar/json", get(tools::exportar_json))
        .route("/exportar/csv", get(tools::exportar_csv))
        .route("/generos", get(tools::generos_get))
        .route("/generos/renombrar", post(tools::generos_renombrar))
        .route("/generos/fusionar", post(tools::generos_fusionar))
        .route("/herramientas/duplicados", get(tools::duplicados_get))
        .route(
            "/herramientas/duplicados/fusionar",
            post(tools::duplicados_fusionar),
        )
        .route("/estado", get(tools::estado_get))
        .route("/estado/backup/{filename}", get(tools::download_backup))
        // Accounts & Settings
        .route(
            "/cuentas",
            get(accounts::cuentas_get).post(accounts::cuentas_create),
        )
        .route("/cuentas/entrar", post(accounts::cuentas_login))
        .route("/cuentas/salir", post(accounts::cuentas_logout))
        .route("/ajustes", get(accounts::ajustes_get))
        .route("/cuentas/ajustes", get(accounts::ajustes_get))
        .route("/ajustes/perfil", post(accounts::ajustes_perfil))
        .route("/ajustes/medios", post(accounts::ajustes_medios))
        .route("/ajustes/tema", post(accounts::ajustes_tema))
        .route("/ajustes/claves", post(accounts::ajustes_claves))
        .route(
            "/ajustes/claves/probar",
            post(accounts::ajustes_claves_probar),
        )
        .route(
            "/ajustes/claves/detectar",
            post(accounts::ajustes_claves_detectar),
        )
        .route("/ajustes/bootstrap", post(accounts::ajustes_bootstrap))
        .route(
            "/ajustes/regenerar-token",
            post(accounts::ajustes_regen_token),
        )
        .route("/ajustes/password", post(accounts::ajustes_password))
        .route(
            "/ajustes/cerrar-otras-sesiones",
            post(accounts::ajustes_cerrar_otras_sesiones),
        )
        .route(
            "/ajustes/eliminar-cuenta",
            post(accounts::ajustes_eliminar_cuenta),
        )
        // Webhooks, iCal & Sync API
        .route("/webhooks/plex/{token}", post(api::webhook_plex))
        .route("/webhooks/jellyfin/{token}", post(api::webhook_jellyfin))
        .route("/ical/{token}", get(api::ical_feed))
        .route(
            "/api/sync/delta",
            get(api::sync_delta_get).post(api::sync_delta_post),
        )
        .route("/sync/pull", post(api::sync_pull))
        .route("/sync/push", post(api::sync_push))
}
