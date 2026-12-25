# Media Catalog v2.0 (Rust) — Progreso

## Macro-Bloque 1: Workspace + motor completo `mc-core` — COMPLETADO

- **Rama**: `v2-rust`
- **Toolchain**: `rustc 1.101.0` / `cargo 1.101.0`
- **Estado de compilación**: `cargo test -p mc-core` (22 unit + 5 integration tests en verde) y `cargo check --workspace` OK.
- **Cuota 5h al cerrar**: `26.3%` (`5h_rem=0.2627`, reset `2026-12-25T06:17:53Z`).

### Workspace
- `Cargo.toml` (members: `crates/mc-core`, `crates/mc-server`, `crates/mc-desktop`).
- `crates/mc-server` y `crates/mc-desktop`: stubs compilables mínimos enlazando `mc-core`.
- `assets/`: estáticos/templates copiados previamente (sin tocar `app/` Python).

### Módulos completados en `crates/mc-core/src/`
- `error.rs`: `McError` + alias `Result<T>`.
- `numeros.rs`: parseo numérico finito (`NaN`/`inf` rechazados), conversión de escala, duraciones (`2h 30m`, `95m`, `120`).
- `models.rs`: `MediaType` (7 tipos), `MediaStatus` (8 estados), `Priority`, `BookFormat`, `EscalaNota`, `format_rating`, structs completos de dominio/DTO (`Usuario`, `MediaItem`, `Episode`, `SeasonMeta`, `Consumo`, `BookQuote`, `ReadingSession`, `AnnualGoal`, `Lista`, `ListMember`, `HouseRecommendation`, `Genero`, `Tag`, `ExternalId`, `ProviderSearchResult`, `ProviderDetails`, `EpisodeData`, `ImportReport`, `DuplicatePair`, `UndoAction`, `SyncPayload`).
- `markdown.rs`: `render_markdown_safe` (`pulldown-cmark` + `ammonia`).
- `config.rs`: `BootstrapConfig` (`bootstrap.toml`), `AppSettings` (`.env` + overrides `settings_kv`), catálogo asistente de proveedores y `detect_provider_from_key_or_url`.
- `db.rs` y `migrations.rs`: `Database` thread-safe con WAL/FK/busy_timeout, backup online pre-v2 con `rusqlite::backup::Backup` + `integrity_check` + permisos `0600`, migración idempotente v1.0.0/v1.1.0→v2.0, tablas nuevas y backfills automáticos (`rating_100`, `external_ids`, `consumos`, `webhook_token`, juegos), backup diario rotativo.
- `auth.rs`: `scrypt` 100% compatible con Python (`N=2^14, r=8, p=1, dklen=64`), verificación en tiempo constante (`subtle`), `auto_single_user`, `RateLimiter` (5 fallos libres, backoff hasta 15m, tope 10k claves), `client_ip`, sesiones HMAC-SHA256.
- `net.rs`: `safe_fetch_bytes` / `safe_fetch_text` anti-SSRF sin TOCTOU (resolución DNS única + `resolve()` fijado + revalidación de hasta 5 redirecciones + límite de stream).
- `covers.rs`: validación magic bytes (JPEG/PNG/WebP/GIF), redimensionado máx. 480px y caché WebP `<data_dir>/covers/<sha256>.webp`.
- `providers/`:
  - `mod.rs` (`detect_input` para paleta `Ctrl+K`)
  - Sin clave: `openlibrary.rs`, `googlebooks.rs`, `wikipedia.rs`, `tvmaze.rs`, `anilist.rs`, `steam_store.rs`, `hltb.rs`, `itunes_rss.rs` (RSS 2.0 + Atom sin truncar en 50 + OPML).
  - Con clave (`test_connection()`): `tmdb.rs`, `igdb_rawg.rs`, `steam_user.rs`, `retroachievements.rs`, `trakt.rs`, `telegram.rs`.
- `repo.rs`: CRUD acotado por `usuario_id`, enriquecimiento seguro (`add_external_id`, nunca sobrescribe `title` por defecto), `episode_stats` excluyendo especiales por defecto + auto-transición a `al_dia`, consumos, season_meta, book_quotes, reading_sessions, annual_goals, listas/compartidas, `mark_watched_together`, house_recommendations, undo_actions, búsqueda/filtros avanzados, sagas y perfil de persona.
- `domain.rs`: recomendaciones locales, `duel_of_three`, actividad/heatmap 365/racha e iCal `.ics` RFC 5545.
- `exports.rs`: JSON v2 completo y CSV UTF-8 con BOM.
- `imports.rs`: JSON v1/v2, `.zip` Letterboxd completo, Goodreads/StoryGraph CSV, IMDb CSV, Trakt CSV, Backloggd/GOG/Epic CSV, OPML.
- `duplicates.rs`: detector de duplicados + `merge_items`.
- `webhooks.rs`: parsers Plex (`media.scrobble`) y Jellyfin (`PlaybackStop >= 90%`).
- `sync.rs`: `export_sync_delta` / `apply_sync_delta`.

### Tests verificados
- Migración real sobre copia temporal de `media-prod-copy.db`: `1 usuario`, `215 media_items`, `2758 episodes`, `4 listas`, `24 generos`, `0 tags`, `104 rating_100`, `126 external_ids`, `96 consumos`, `webhook_token` (32 hex), `auto_single_user = Pablo`, `integrity_check = ok`, backup `media-pre-v2.db` creado e idempotencia confirmada.
- Migración sintética v1.0.0.
- Compatibilidad real `scrypt` con `python3 hashlib.scrypt(..., n=16384, r=8, p=1, dklen=64)`.
- Parsers RSS (>50 episodios), Atom, OPML, AniList, TVMaze, Steam Store, HLTB, anti-SSRF, magic bytes + resize WebP, Markdown sanitizado, Letterboxd `.zip`, Goodreads/IMDb/Games/OPML CSV, round-trip JSON v2, fusión de duplicados, iCal `.ics`, webhooks Plex/Jellyfin y sync delta.

### Siguiente paso concreto (Macro-Bloque 2)
- Implementar `crates/mc-server` (Axum + plantillas Askama/Maud/HTML + HTMX + assets embebidos/estáticos + rutas auth/catálogo/búsqueda/proveedores/webhooks/sync/export/import + scheduler Tokio).

## Macro-Bloque 2: `mc-server` + Interfaz completa «Calma Editorial y Desplegables» — COMPLETADO

- **Rama**: `v2-rust`
- **Estado de compilación**: `cargo clippy -p mc-core -p mc-server -- -D warnings` (0 errores) y `cargo test -p mc-core -p mc-server` (22 unit + 5 integration en `mc-core`, 3 integration en `mc-server` — 100% en verde).
- **Cuota 5h al cerrar**: `19.6%` (`5h_rem=0.1957`, reset `2026-12-25T06:17:53Z`).

### Módulos completados en `crates/mc-server/src/`
- `lib.rs` / `main.rs`: expone `build_state`, `build_app`, `serve` (reutilizable por `mc-desktop`) y binario servidor CLI/Docker.
- `assets.rs`: `rust-embed` de `assets/templates/` y `assets/static/` con cache-busting SHA256 (`static_url`), `/static/{*path}` y `/covers/{filename}` validando basename seguro.
- `middleware.rs`: `HostPermitido`, `CSRFProtection` estricto (excluye `/webhooks/*`, `/sync/*`, `/api/sync/*`), `SecurityHeaders` + CSP sin `'unsafe-inline'` en `script-src`, HTTP Basic Auth opcional con `RateLimiter`, sesión firmada HMAC-SHA256 y `auto_single_user`.
- `templates.rs`: `minijinja` desde plantillas embebidas con filtros (`format_rating`, `rating_display`, `tipo_label`, `tipo_plural`, `estado_label`, `markdown`, `cover_src`, `truncate_chars`, `hours_fmt`, `pct`, `urlencode`) y `hx_toast_header` ASCII-seguro (`\uXXXX`).
- `scheduler.rs`: Tokio background scheduler (backup diario rotativo 04:45 local, refresco periódico de seguidos con avisos Telegram agrupados, sync Steam opcional) + `JobStatusRegistry` para `/estado`.
- `routes/`:
  - `home.rs`: `/salud`, `/`, `/bienvenida`, `/paleta`, `/tengo-tiempo`, `/sugerencia`, `/duelo`.
  - `catalog.rs`: `/catalogo`, `/catalogo/lote`, `/catalogo/completar-portadas`, `/manual`, `/agregar`, `/persona`, `/sagas`.
  - `item.rs`: `/item/{id}`, editar, eliminar, micro-acciones HTMX (`estado`, `nota`, `favorito`, `progreso`, `episodio/toggle`, `marcar-hasta`, `temporada/marcar`, `temporada/nota`, `especiales`), consumos, citas, sesiones, subida portada, recomendar casa y `/deshacer/{action_id}`.
  - `lists.rs`: `/listas`, `/listas/{id}`, ranking/reordenar, listas inteligentes, compartidas de casa (`visto-juntos`) y export MD/CSV.
  - `activity.rs`: `/actividad` (heatmap 365 días + reto anual), `/calendario`, `/estadisticas`, `/estadisticas/wrapped`.
  - `tools.rs`: `/importar` (JSON v1/v2, Letterboxd `.zip`, Goodreads, IMDb, Trakt, Juegos, OPML), `/exportar/json`, `/exportar/csv`, `/generos`, `/herramientas/duplicados`, `/estado`, `/estado/backup/{filename}`.
  - `accounts.rs`: `/cuentas`, `/ajustes`, `/cuentas/ajustes`, perfil, tema, asistente de claves API + autodetectar/probar, bootstrap, regenerar token webhook y borrado de cuenta.
  - `api.rs`: `/webhooks/plex/{token}`, `/webhooks/jellyfin/{token}`, `/ical/{token}` (`.ics`), `/api/sync/delta`, `/sync/pull`, `/sync/push`.

### UI/UX «Calma Editorial y Desplegables» (`assets/`)
- `assets/static/css/style.css`: añadidos los 5 temas (`vintage-dark`, `vintage-light`, `oled-black`, `nordic-slate`, `clean-light`), colores `--c-anime`/`--c-manga`, shell lateral con grupos desplegables, barra móvil de 5 botones, acordeones `<details>`, popovers, `<dialog>`, heatmap 365, tabla densa, barra de lote y toasts con Deshacer.
- `assets/static/js/{tema,app,catalogo,stats}.js`: cero `<script>` inline, persistencia nav en `localStorage`, popovers/diálogos accesibles (`Ctrl+K`, `/`, `?`, `Esc`), spoilers, toasts con Undo, bulk edit y Wrapped PNG via Canvas.
- 28 plantillas MiniJinja en `assets/templates/` (shell `base.html`, 8 parciales HTMX y 19 páginas).

### Siguiente paso concreto (Macro-Bloque 3)
- Implementar `crates/mc-desktop` arrancando `mc-server::serve` embebido en `127.0.0.1:<puerto_efimero>` dentro de WebView/tray de escritorio.

## Macro-Bloque 3: `mc-desktop` (Tauri v2) + Docker endurecido + CI/CD Multi-OS + Preview `:8092` — COMPLETADO

- **Rama**: `v2-rust`
- **Tests y Clippy**: `cargo test --workspace` (37/37 tests en verde: `mc-core` 22 unit + 5 integration, `mc-server` 3 integration, `mc-desktop` 7 unit) y `cargo clippy --workspace --exclude mc-desktop -- -D warnings` (0 errores).
- **Cuota 5h al cerrar**: `17.0%` (`5h_rem=0.1703`, reset `2026-12-25T06:17:53Z`).

### `crates/mc-desktop` (Tauri v2 con feature opcional `gui`)
- `Cargo.toml` y `build.rs`: feature `gui` desacoplada para compilar/testear la lógica en headless Linux sin `libwebkit2gtk-4.1-dev`; en Windows/macOS/Linux con WebKit y GitHub Actions compila `--features gui`.
- `tauri.conf.json` e `icons/`: generado set completo (`32x32.png`, `128x128.png`, `128x128@2x.png`, `icon.png`, `icon.ico`, `icon.icns`) desde `assets/static/icon-512.png`, identifier `com.pablors.mediacatalog`, targets `["msi", "nsis", "deb", "appimage", "dmg"]`.
- `src/launcher.rs`: arranca `mc-server` embebido en `127.0.0.1:0` (modo `Local` / `SyncDocker`) o devuelve URL normalizada (`RemoteDocker`).
- `src/game_tracker.rs`: monitor de procesos con `sysinfo` que normaliza `.exe`/mayúsculas y acumula `playtime_hours` en SQLite sin duplicados.
- `src/updater.rs`: parser semver + comprobación contra GitHub Releases API (`PabloRS98/Content-Media-Manager/releases/latest`) con selección de asset por SO.
- `src/tray.rs`: menú System Tray (*Abrir*, *Buscar / Añadir (`Ctrl+K`)*, *+1 episodio rápido*, *Cambiar carpeta de datos*, *Arrancar con el sistema*, *Minimizar a bandeja*, *Salir*).
- `src/main.rs`: modo GUI Tauri v2 (tray, cierre configurable, selector nativo de carpeta para `bootstrap.toml`, notificaciones, autostart, updater, `game_tracker`) y modo CLI headless (`--print-config`, `--check-update`, servidor en `127.0.0.1:0`).

### Docker endurecido y GitHub Actions
- `crates/mc-server/src/main.rs`: añadido flag `--healthcheck` nativo en Rust (~10 ms, sin Python ni curl).
- `Dockerfile`, `docker-entrypoint.sh`, `.dockerignore`, `docker-compose.v2.yml`: multi-stage (`rust:1-bookworm` → `debian:bookworm-slim` + `ca-certificates` + `gosu`), binario `mc-server` stripped de `19 MB`, imagen total `157 MB`, `read_only`, `cap_drop: ALL`, `no-new-privileges`, `chown` condicional rápido.
- `.github/workflows/ci.yml`: `rust-check` (`fmt`, `clippy`, `test`) + `docker-smoke` endurecido con migración sintética v1.0.
- `.github/workflows/release.yml`: Docker multi-arch (`linux/amd64`, `linux/arm64`) a GHCR + matriz Tauri v2 (`windows-latest` `.msi`/`.exe`, `ubuntu-22.04` `.deb`/`.AppImage`, `macos-latest` `.dmg`).
- `README-v2.md`: guía breve de Docker, instaladores y migración v1→v2.

### Preview real en vivo (`:8092`, sin tocar `:8002`)
- Imagen: `media-catalog-rs:v2-preview` (`157 MB`, binario `19 MB`).
- Contenedor `media-catalog-v2-preview` en `healthy`, logs limpios, backup automático `media-pre-v2.db` (`1012K`) creado.
- Contenedor original `media-catalog` (`:8002`) intacto: `Up 4 days (healthy)`.
- Tiempos de respuesta (`Host: localhost:8092`):
  - `/salud`: `200` (`1.2 ms`)
  - `/`: `200` (`44.0 ms`, auto-login `Pablo`)
  - `/catalogo`: `200` (`9.3 ms`)
  - `/listas`: `200` (`4.3 ms`)
  - `/sagas`: `200` (`2.1 ms`)
  - `/actividad`: `200` (`7.4 ms`)
  - `/calendario`: `200` (`3.9 ms`)
  - `/estadisticas`: `200` (`5.2 ms`)
  - `/ajustes`: `200` (`1.4 ms`)
  - `/estado`: `200` (`2.1 ms`)
