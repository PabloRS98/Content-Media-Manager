<p align="center">
  <img src="assets/static/icon-512.png" alt="Helicon logo" width="112" height="112">
</p>

# Helicon

[![CI](https://github.com/PabloRS98/Helicon/actions/workflows/ci.yml/badge.svg)](https://github.com/PabloRS98/Helicon/actions/workflows/ci.yml)
[![Docker image](https://img.shields.io/badge/image-ghcr.io-blue)](https://github.com/PabloRS98/Helicon/pkgs/container/helicon)
[![License: MIT](https://img.shields.io/badge/license-MIT-blue.svg)](LICENSE)
[![Release](https://img.shields.io/github/v/release/PabloRS98/Helicon)](https://github.com/PabloRS98/Helicon/releases/latest)

> **Formerly known as Media Catalog (`Content-Media-Manager`).** Renamed to **Helicon** after **Mount Helicon** in Greek mythology — the home of the nine Muses where all the arts lived together — reflecting the goal of bringing books, movies, series, anime, manga, video games, and podcasts under one calm roof.

A local-first, self-hosted catalog written in **Rust** for books, movies,
series, anime, manga, video games, and podcasts — with zero cloud dependency,
zero paid APIs, and **automatic v1 → v2 SQLite migration**. Runs both as a
hardened **Docker container** and as native **desktop installers** (Windows,
Linux, macOS) powered by **Tauri v2**.

![Home](docs/screenshots/home.png)

## Download & Install

[![Download Windows](https://img.shields.io/badge/Windows-.exe%20%2F%20.msi-0078D6?style=for-the-badge&logo=windows&logoColor=white)](https://github.com/PabloRS98/Helicon/releases/latest)
[![Download Linux](https://img.shields.io/badge/Linux-.AppImage%20%2F%20.deb-FCC624?style=for-the-badge&logo=linux&logoColor=black)](https://github.com/PabloRS98/Helicon/releases/latest)
[![Download macOS](https://img.shields.io/badge/macOS-.dmg-000000?style=for-the-badge&logo=apple&logoColor=white)](https://github.com/PabloRS98/Helicon/releases/latest)
[![Docker GHCR](https://img.shields.io/badge/Docker-ghcr.io-2496ED?style=for-the-badge&logo=docker&logoColor=white)](https://github.com/PabloRS98/Helicon/pkgs/container/helicon)

> **Note on unsigned desktop installers**: All desktop installers are built automatically in GitHub Actions at zero cost without a paid code-signing certificate. On first launch, Windows SmartScreen or macOS Gatekeeper may ask you to confirm (*More info → Run anyway* / *Right-click → Open*).

<details>
<summary>More screenshots (onboarding, catalog, movies, series, games, podcasts, item detail, calendar, stats, import, settings)</summary>

![Onboarding & visible media](docs/screenshots/bienvenida.png)
![Catalog](docs/screenshots/catalog.png)
![Movies](docs/screenshots/peliculas.png)
![Series](docs/screenshots/series.png)
![Games](docs/screenshots/juegos.png)
![Podcasts](docs/screenshots/podcast.png)
![Item detail](docs/screenshots/detail.png)
![Monthly calendar](docs/screenshots/calendario.png)
![Stats](docs/screenshots/stats.png)
![Import](docs/screenshots/importar.png)
![Settings & category colors](docs/screenshots/ajustes.png)

</details>

## What's new in v2.0

- **Rust workspace (`mc-core` + `mc-server` + `mc-desktop`)**: single static-linked server binary with embedded templates and static assets (`rust-embed`), bundled SQLite (`rusqlite`), `rustls-tls`, and built-in `--healthcheck` (no Python or `curl` inside the Docker image).
- **7 media types**: books, movies, series, anime, manga, video games, and podcasts.
- **8 statuses**: `wishlist`, `pendiente`, `en_progreso`, `al_dia`, `en_pausa`, `completado`, `abandonado`, `descartado`.
- **Calma Editorial y Desplegables UI**: calm editorial layout powered by progressive-disclosure dropdowns/accordions, 5 WCAG AA themes (upward `Tema ▴` popover on desktop + quick selector inside `Más ▾` on mobile), a unified `Ctrl+K` / `/` search & add palette (local + live internet search + URL/ISBN detection), card `⋯` menus, and poster sizes `S/M/L`, list, and table views.
- **Quick Onboarding (`/bienvenida`), visible media & custom colors**: 30-second interactive guide explaining the basics, per-user toggle to show only the media types you actually use (hiding the rest without deleting any data), and live **custom color pickers** for each category with one-click reset.
- **Zero-config keyless metadata**: Open Library, Google Books (low volume), Wikipedia, TVMaze, AniList (Anime/Manga), Steam Store (2:3 `library_600x900.jpg` covers), HowLongToBeat, and iTunes Search + full RSS 2.0 / Atom feeds (no 50-episode cap) work out of the box with zero keys.
- **Optional BYOK Wizard (`/ajustes`)**: guided links, format auto-detection, and live `"Probar"` buttons for TMDB, RAWG, IGDB, Google Books (higher quota), Steam library import & auto-sync, RetroAchievements, Trakt, and Telegram notifications.
- **Rich tracking**: rewatches/rereads (`consumos`), quotes, reading sessions, annual goals, ranked/smart/shared household lists, per-episode ratings/timestamp notes & `<audio>` playback, Undo toasts, duplicate detector & merger, 365-day heatmap, 7-column monthly calendar + RFC 5545 `.ics` export, and shareable *Wrapped* PNG summary.
- **Imports, exports & integrations**: Letterboxd `.zip`, Goodreads/StoryGraph CSV, IMDb CSV, Trakt CSV, Backloggd/GOG/Epic CSV, OPML, 1-click Steam library import, full JSON v2 / CSV export, Plex/Jellyfin webhooks, and differential Docker ↔ Desktop sync.
- **Hardened security**: DNS-pinned anti-SSRF fetcher, local WebP cover cache, sanitized Markdown (`pulldown-cmark` + `ammonia`), Python-compatible `scrypt` authentication, HMAC-SHA256 sessions, proxy-aware rate limiting, strict CSP/CSRF/Host checks, and `read_only` container with `cap_drop: ALL`.

## Architecture

- `crates/mc-core`: models, SQLite storage, automatic idempotent v1 → v2 migrations with pre-migration backup (`media-pre-v2.db`), auth, metadata providers, importers/exporters, webhooks, duplicate merger, and sync.
- `crates/mc-server`: Axum 0.8 + MiniJinja + HTMX HTTP server with all templates and assets embedded via `rust-embed`, background scheduler, and `--healthcheck`.
- `crates/mc-desktop`: Tauri v2 desktop shell (optional `gui` feature). Runs embedded `mc-server` on `127.0.0.1:0` in `Local` / `SyncDocker` mode or connects to a remote Docker instance, plus optional `sysinfo` game process tracking, keyless GitHub Releases updater, and system tray.

## Quick start (Docker)

```bash
git clone https://github.com/PabloRS98/Helicon.git
cd Helicon
cp .env.example .env   # optional: every API key is optional and configurable in /ajustes
docker compose up -d --build
```

Or using the prebuilt multi-arch image (`linux/amd64`, `linux/arm64`):

```bash
docker run -d --name media-catalog \
  -p 127.0.0.1:8002:8000 \
  -v media-catalog_data:/data \
  --read-only --tmpfs /tmp \
  --cap-drop ALL --cap-add CHOWN --cap-add SETUID --cap-add SETGID \
  --security-opt no-new-privileges:true \
  ghcr.io/pablors98/helicon:latest
```

Open `http://127.0.0.1:8002`.

### Automatic migration from v1.x

When started against an existing v1.0/v1.1 `media.db` volume:
1. `docker-entrypoint.sh` adjusts `/data` ownership for uid `1000` if needed.
2. `mc-core` takes an online SQLite backup to `/data/backups/media-pre-v2.db` (`0600`) and verifies `integrity_check`.
3. Additive, idempotent v1 → v2 migrations and backfills (`rating_100`, `external_ids`, `consumos`, `webhook_token`, game playtime) run automatically.

## Desktop installers (Windows / Linux / macOS)

Built automatically via `.github/workflows/release.yml` on `v*.*.*` tags:
- **Windows**: `.msi` and `.exe` (NSIS)
- **Linux**: `.deb` and `.AppImage`
- **macOS**: `.dmg`

Download them from the [releases page](https://github.com/PabloRS98/Helicon/releases/latest).

## Configuration

Every setting in `.env.example` is optional — the app works with zero keys. You can also manage and test optional API keys directly from `/ajustes`.

| Variable | Purpose |
|---|---|
| `MEDIA_BIND` / `MEDIA_PORT` | Host bind address and port in Docker Compose (defaults: `127.0.0.1` / `8002`) |
| `DB_PATH`, `BACKUP_KEEP`, `TIMEZONE` | SQLite path (`/data/media.db`), backup retention (`14`), and timezone |
| `ENABLE_AUTH`, `AUTH_USERNAME`, `AUTH_PASSWORD` | Optional HTTP Basic auth when exposing beyond loopback |
| `ALLOWED_HOSTS`, `TRUSTED_ORIGINS`, `SECURE_COOKIES` | Reverse proxy / HTTPS hardening settings |
| `TMDB_API_KEY`, `RAWG_API_KEY`, `IGDB_CLIENT_ID`, `IGDB_CLIENT_SECRET` | Optional free metadata keys (movies/series/games) |
| `GOOGLE_BOOKS_API_KEY` | Optional higher free quota for Google Books |
| `STEAM_API_KEY`, `STEAM_ID` | Optional 1-click Steam library import & playtime sync |
| `RA_USERNAME`, `RA_API_KEY`, `TRAKT_CLIENT_ID` | Optional RetroAchievements & Trakt integrations |
| `TELEGRAM_BOT_TOKEN`, `TELEGRAM_CHAT_ID` | Optional episode & release notifications |

## Development

```bash
# Headless checks & tests (no GUI libs required)
cargo fmt --all -- --check
cargo clippy --workspace --exclude mc-desktop -- -D warnings
cargo test --workspace

# Run server locally
DB_PATH=./data/media.db cargo run -p mc-server

# Inspect desktop config (headless)
cargo run -p mc-desktop -- --print-config

# Build desktop GUI (Tauri v2; on Debian/Ubuntu install libwebkit2gtk-4.1-dev libayatana-appindicator3-dev librsvg2-dev libssl-dev patchelf)
cargo build --release -p mc-desktop --features gui
```

## Changelog

See [CHANGELOG.md](CHANGELOG.md) and the [releases page](https://github.com/PabloRS98/Helicon/releases).

## Contributing

Issues and pull requests are welcome — see [CONTRIBUTING.md](CONTRIBUTING.md).

## Support

Helicon is free, local-first, and open source with zero paid servers or APIs. If you find it useful and want to support development:

[![Buy Me a Coffee](https://img.shields.io/badge/Buy%20Me%20a%20Coffee-pablors-FFDD00?style=for-the-badge&logo=buy-me-a-coffee&logoColor=black)](https://buymeacoffee.com/pablors)

## License

MIT — see [LICENSE](LICENSE).
