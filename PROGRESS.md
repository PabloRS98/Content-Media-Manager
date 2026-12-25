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
