# Contributing

Thanks for considering a contribution.

## Setup

Media Catalog v2.0 is a Rust workspace (`crates/mc-core`, `crates/mc-server`, `crates/mc-desktop`) with embedded templates and static assets in `assets/`.

```bash
cargo fmt --all -- --check
cargo clippy --workspace --exclude mc-desktop -- -D warnings
cargo test --workspace
DB_PATH=./data/media.db cargo run -p mc-server
```

To build the Tauri v2 desktop app on Linux (Ubuntu/Debian), install:

```bash
sudo apt-get install -y --no-install-recommends \
  libwebkit2gtk-4.1-dev libayatana-appindicator3-dev librsvg2-dev libssl-dev patchelf
cargo build --release -p mc-desktop --features gui
```

## Guidelines

- Keep it dependency-light: no Node/npm build step, no paid APIs, no required external services beyond SQLite.
- New metadata sources must have a free tier and must be optional — the app must keep working with every API key empty.
- Preserve the *Calma Editorial y Desplegables* UI style: clean screens, progressive disclosure via dropdowns/accordions, accessible contrast across all 5 themes, and mobile-first ergonomics.
- Schema changes in `crates/mc-core/src/migrations.rs` must be additive and idempotent, preserving upgrades from v1.0 and v1.1 SQLite databases without data loss.
- Run `cargo fmt --all -- --check`, `cargo clippy --workspace --exclude mc-desktop -- -D warnings`, and `cargo test --workspace` before opening a PR. CI also builds the hardened Docker image and tests automatic v1 → v2 migration.
- Open an issue for anything non-trivial before writing code so we can agree on the approach first.

## Releases

Push a SemVer tag `vX.Y.Z` after updating `CHANGELOG.md` and workspace crate versions. `.github/workflows/release.yml` automatically publishes multi-arch Docker images (`ghcr.io/pablors98/content-media-manager`) and desktop installers (`.msi`/`.exe`, `.deb`/`.AppImage`, `.dmg`).
