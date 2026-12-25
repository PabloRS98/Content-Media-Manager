# Media Catalog v2.0 (Rust)

Media Catalog v2.0 reescribe el motor y servidor web en Rust (`mc-core` + `mc-server`) y añade una app de escritorio nativa con Tauri v2 (`mc-desktop`) manteniendo la interfaz *Calma Editorial*, el modo local-first y compatibilidad total con bases de datos SQLite de v1.x.

## Arquitectura del workspace

- `crates/mc-core`: modelos, SQLite (`rusqlite` bundled), migraciones automáticas v1→v2 con backup previo, autenticación, proveedores de metadatos (TMDB, TVMaze, AniList, Open Library, Google Books, RAWG, IGDB, Steam, RetroAchievements, iTunes, Trakt, Telegram), importación/exportación y sincronización.
- `crates/mc-server`: servidor HTTP/HTML con Axum + MiniJinja + HTMX + `rust-embed` (todos los assets estáticos y plantillas embebidos en un único binario). Incluye `--healthcheck` integrado (cero Python/curl en la imagen Docker).
- `crates/mc-desktop`: shell de escritorio Tauri v2 (con feature opcional `gui`):
  - En modo `Local` o `SyncDocker` levanta `mc-server` embebido en `127.0.0.1:0`.
  - En modo `RemoteDocker` apunta directamente a la URL de tu servidor.
  - Incluye `game_tracker` opcional con `sysinfo`, `updater` contra GitHub Releases y menú de System Tray.

## Despliegue con Docker (endurecido)

Imagen multi-stage (`rust:1-bookworm` → `debian:bookworm-slim` + `ca-certificates` + `gosu`), compatible con filesystem `read_only`, `cap_drop: ALL` y `no-new-privileges`.

```bash
docker build -t media-catalog-rs:v2 .
docker compose -f docker-compose.v2.yml up -d
```

### Migración automática desde v1.x

Al arrancar sobre un volumen con `media.db` de v1.x:
1. `docker-entrypoint.sh` corrige de forma condicional el propietario de `/data` (uid `1000`).
2. `mc-core` crea automáticamente una copia de seguridad en `/data/backups/media-pre-v2.db`.
3. Aplica las migraciones idempotentes v1→v2 y deja el servidor listo en el puerto `8000` (mapeado a `8002` en el compose).

## App de escritorio (Windows / macOS / Linux)

Los instaladores se generan automáticamente en GitHub Actions (`.github/workflows/release.yml`) al publicar un tag `v*.*.*`:

- **Windows**: `.msi` y `.exe` (NSIS)
- **Linux**: `.deb` y `.AppImage`
- **macOS**: `.dmg`

### Compilación y tests sin GUI (headless)

```bash
cargo test --workspace
cargo clippy --workspace --exclude mc-desktop -- -D warnings
cargo run -p mc-desktop -- --print-config
```

### Compilación con GUI (Tauri v2)

```bash
# En Linux Ubuntu/Debian instalar primero:
# libwebkit2gtk-4.1-dev libayatana-appindicator3-dev librsvg2-dev libssl-dev patchelf
cargo build --release -p mc-desktop --features gui
```
