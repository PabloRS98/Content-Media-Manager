# Changelog

All notable changes to this project are documented here. Format loosely
follows [Keep a Changelog](https://keepachangelog.com/en/1.0.0/).

## [Unreleased]

### Changed (Rebrand to Helicon)

- Renamed **Media Catalog** (`Content-Media-Manager`) to **Helicon** across UI, PWA manifest, Tauri desktop bundle, iCal/notifications, and documentation.

## [2.0.0] — 2026-12-25

### Changed (Helicon v2.0 — Rust rewrite)

- Rewrote the backend and engine as a Rust workspace (`mc-core`, `mc-server`, `mc-desktop`) with bundled SQLite, `rustls-tls`, embedded templates/assets (`rust-embed`), and a built-in `--healthcheck` (no Python or `curl` in the Docker image).
- Added native Tauri v2 desktop installers (Windows `.msi`/`.exe`, Linux `.deb`/`.AppImage`, macOS `.dmg`) with local embedded server mode, optional remote Docker mode, `sysinfo` game tracker, keyless GitHub Releases updater, and system tray.
- Automatic, idempotent v1.0/v1.1 → v2.0 SQLite migrations with online pre-migration backup (`/data/backups/media-pre-v2.db`) and backfills for `rating_100`, `external_ids`, `consumos`, `webhook_token`, and game playtime.
- Expanded to 7 media types (`libro`, `pelicula`, `serie`, `anime`, `manga`, `videojuego`, `podcast`) and 8 statuses with *Calma Editorial y Desplegables* UI, 5 WCAG AA themes (including mobile quick-switcher inside `Más ▾`), unified `Ctrl+K` palette with live external search and URL/ISBN detection, and responsive mobile polish (touch targets, horizontal scrollable tabs, 16 px inputs to avoid auto-zoom).
- Added keyless providers (TVMaze, AniList, Steam Store 2:3, HowLongToBeat, full RSS 2.0/Atom + OPML podcasts, Wikipedia) plus guided BYOK wizard with live connection tests for TMDB, RAWG, IGDB, Google Books, Steam import/auto-sync, RetroAchievements, Trakt, and Telegram.
- Added rewatches (`consumos`), quotes, reading sessions, annual goals, ranked/smart/shared household lists, per-episode notes/ratings/`<audio>`, Undo toasts, duplicate detector/merger, 365-day heatmap, 7-column monthly calendar + `.ics`, *Wrapped* PNG summary, Letterboxd `.zip` import, Plex/Jellyfin webhooks, and differential Docker ↔ Desktop sync.
- Removed legacy Python v1 application files, updated `.github/dependabot.yml` from `pip` to `cargo`, and updated GitHub Actions SHAs across CI and Release workflows (superseding Dependabot PRs #68–#72, #77, #78).

## [1.1.0] — 2026-10-28

The redesign plus the second and third technical audits. Findings are
tracked by id (`MC-*` for the second audit, `R3-*` for the third, see
[docs/AUDITORIA-3.md](docs/AUDITORIA-3.md)); each entry below names the id
it closes.

### Upgrade notes

- **Back up `/data` before upgrading.** Several migrations run on the first
  start and reshape existing data: genres move to their own table, IMDb ids
  become `imdb:tt…`, and `usuario_id` becomes a real foreign key. They run
  unattended (container entrypoint or `init_db()`); pin `:1.0.0` if you are
  not ready.
- SQLite foreign keys are now enforced (`PRAGMA foreign_keys=ON`).
- Open sessions stay valid. The cookie now expires after 90 days; behind an
  HTTPS reverse proxy you can set `SECURE_COOKIES=true`.
- Dates ("watched on", "finished on", the diary, the calendar) now follow
  `TIMEZONE`. Set it to your zone (e.g. `Europe/Madrid`) if it is still `UTC`.
- Running outside Docker: install with
  `pip install --require-hashes -r requirements.txt` (dependencies are now
  locked with hashes).

### Added

- **Redesign: a refined "vintage archive".** Same identity — ebony and aged
  paper, brass accent, editorial serif for titles — but the cover is now the
  star. Navigation moves to a **sidebar** grouped into Library / Organise /
  Tools, with a search box (`/` focuses it); on phones it becomes a **bottom
  tab bar** with four destinations and a "More" sheet. The old top bar had
  eleven links that no longer fit at 1280 px (the theme button was cut off)
  and scrolled sideways on a phone. Catalog cards are **posters**: no frame,
  status stamp and rating over the cover, title and progress below. Each media
  type gets a muted **colour of its own** (ochre, garnet, petrol, olive, plum)
  used in icons, charts and accents. The item page has a **cinematic header**
  with the cover blurred behind it. Ratings are shown as **stars** (half
  stars; still stored 1-10, so imports and stats are unchanged). The home page
  greets you by name and leads with a "Continue" block with big progress bars.
  Lists show a fan of their covers. Import is a grid of sources with
  **drag-and-drop** for the CSV. Subtle entry animations and page transitions,
  all disabled under `prefers-reduced-motion`.
- **One-click actions on the item page.** Change status (Por ver / Viendo /
  Visto…) with one click, rate by clicking the stars, and log progress
  (`+1`, `+10`, or a value) — before, all three meant opening a twenty-field
  dialog. They share the date rules of the full form (`metadata.cambiar_estado`),
  so the diary sees the same thing whichever way you go. Advancing something
  pending starts it; reaching the total does not finish it — that is your call.
- **Keyboard shortcuts.** `/` search, `n` add, `e` edit, `t` theme, `g` then a
  letter to jump (`g i` home, `g l` books, `g e` stats…), `?` for the list.
- Marking an episode now returns you **to that episode** (`#ep-N`) instead of
  the top of a page with five seasons open.

### Changed

- **Third audit, seventh batch — sessions, network, dates, frontend and
  supply chain (closes the audit):**
  - **[R3-M4]** "Sign out everywhere else" in account settings; changing the
    password does it too (`sesion_version` in the cookie). The session cookie
    expires after 90 days and can be marked `Secure` with `SECURE_COOKIES`.
  - **[R3-M6]** Podcast feeds: only globally routable addresses (Tailscale's
    `100.64/10` and IPv4-mapped IPv6 were let through), and redirects are
    followed by hand, re-checking every hop. **[R3-B26]** Feeds that declare
    a `DOCTYPE`/`ENTITY` or exceed 5 MB are rejected.
  - **[R3-M11]** "Today" is computed in `TIMEZONE` everywhere (`fechas.hoy()`):
    an episode watched at 00:30 in Madrid was stored with yesterday's date.
  - **[R3-M10]** The diary shows a book started in March and finished in
    April under March too. **[R3-M18]** Things you finished and rated 4 or
    less no longer drive "because you liked…" recommendations.
  - **[R3-M19]** The item page and `/calendario` no longer run one query per
    list / per series. **[R3-B3]** A search with a thousand words no longer
    crashes SQLite. **[R3-B17]** External search says whether the query is
    too short or the API key is missing. Stats by decade grouped 1999 apart
    from 1990 (`/` instead of `//`).
  - **Frontend [R3-M26..M30, R3-B6, B7, B27..B34]:** CSP without inline
    scripts, `no-store` on HTML and a `Permissions-Policy`; PNG app icons;
    visible focus on carousel arrows, 44 px touch targets, `aria-live` on
    HTMX regions, one live region for toasts, contrast fixes for form
    borders and avatars, a print stylesheet, data tables behind every chart
    and a consistent heading hierarchy.
  - **Supply chain [R3-M25, R3-B18..B25]:** dependencies locked with hashes
    from `requirements*.in` and installed with `--require-hashes` in CI and
    the image; base image pinned by digest; Dependabot also for Docker; one
    healthcheck; CI enforces 80 % coverage; every migration is tested
    downgrading as well as upgrading.
- **Third audit, sixth batch — your data, integrity and covers:**
  - **[R3-M21]** Export your account from its settings: JSON with everything
    (episodes, genres, tags, lists) or CSV for a spreadsheet. **Delete an
    account** with its whole catalog (type its name, and its password if it
    has one). `/estado` downloads a fresh copy of the database when there is
    one account or Basic auth is on (the file holds every account's password
    hashes, so it is not offered otherwise).
  - **[R3-B9]** SQLite foreign keys are enforced (`PRAGMA foreign_keys=ON`),
    and `usuario_id` is now a real foreign key with `ON DELETE CASCADE` — the
    accounts migration had added the column without it, so migrated databases
    and fresh ones differed. `alembic check` is clean.
  - **[R3-A4]** "Fill in covers" no longer gets stuck on the same 30 items:
    items searched without luck go to the back of the queue
    (`cover_checked_at`). **[R3-B14]** An item whose search failed because an
    API errored (quota, timeout) is not counted as searched.
  - **[R3-B15]** The daily backup is written to a temporary file, checked with
    `integrity_check` and only then swapped in: a failure halfway no longer
    destroys the good one. **[R3-B5]** Backups are `chmod 600`.
  - **[R3-B10]** Indexes on the second column of each bridge table: filtering
    by genre or tag was a full scan.
- **Third audit, fifth batch — importers:**
  - **[R3-M14]** Duplicates are matched on normalised title (accents, case and
    punctuation ignored) **and year**: "Dune" (1984) and "Dune" (2021) are no
    longer merged. Books also compare the author.
  - **[R3-M15]** IMDb ids have one form, `imdb:tt…` (a data migration fixes
    the ones Trakt stored bare), so IMDb and Trakt recognise the same film and
    Trakt imports get covers. `/agregar` warns when what you add looks like
    something you already have (it still adds it).
  - **[R3-M16]** A duplicate **completes** the existing item instead of being
    dropped: missing rating, year, finish date… are filled in and the status
    only moves forward (never back, and "abandoned" is left alone). Importing
    Letterboxd's `ratings.csv` after `watched.csv` used to bring zero ratings.
    Re-importing Steam updates the hours played. The result page counts them.
  - **[R3-M17]** StoryGraph date ranges (`2022/01/05-2022/02/10`) give start
    and finish dates (it stored 1 January); a Goodreads "read" book without
    a date falls back to "Date Added" instead of being invisible in stats.
  - **[R3-B12]** Letterboxd: "Watched Date" wins over "Date" (the day the diary
    entry was written).
  - **[R3-B13]** CSVs saved by Excel with `;` are read.
  - **[R3-B1] [R3-B2]** One number parser (`app/numeros.py`) for forms and
    CSVs: finite and within a sane range, or empty. `inf` or a 30-digit year
    in a crafted POST left the home page, catalog, item page and stats
    returning 500 until the database was edited by hand. A CSV field over
    128 KB is reported instead of a 500, and nothing is imported.
  - **[R3-M20]** Imports run in the threadpool: a 5 000-row CSV used to block
    the event loop and freeze the app for every tab and account.
  - **[R3-M9]** Adding something "in progress" sets its start date.
  - **[R3-B16]** The IMDb importer moved to `services/imports.py` and shares
    its column reader and date parser (there were two diverging copies).
- **Third audit, fourth batch — CI and releases:**
  - **[R3-A5]** The Docker image is published only after the **whole** CI
    passes. Publishing lived in its own workflow, gated by a copy of the
    tests alone, so a push to `main` published `latest` with `pip-audit`, the
    hardened-image smoke test or the 1.0.0 migration in red. It is now the
    last job of `ci.yml` (`docker-publish.yml` is gone).
  - **[R3-M22]** Release process in `CONTRIBUTING.md`. Pushing a `vX.Y.Z` tag
    runs the full CI and publishes `:X.Y.Z` and `:X.Y`, which never move;
    `latest` still follows `main`.
  - **[R3-M23]** Every action is pinned to a commit SHA (version in a
    comment, kept up to date by Dependabot), and the workflow token is
    `contents: read` except in the publish job.
  - **[R3-M24]** `CONTRIBUTING.md` said to change the schema with
    `ensure_columns()`; it is Alembic since MC-M4, and the guide now explains
    how to write and check a migration.
- **Third audit, third batch — following series and podcasts:**
  - **[R3-A3]** A series you are up to date with no longer goes silent.
    Watching the last aired episode marks it completed, and the daily job
    skipped completed series, so the next episode or season never arrived:
    no episode, no Telegram alert, nothing in "Coming up". Completed TMDB
    series are refreshed too, and one with an episode aired *after* you
    completed it goes back to "in progress". Announced-but-unaired episodes
    don't reopen it, but they do show in "Coming up".
  - **[R3-M12]** Episodes already stored get TMDB's later updates: air date,
    name, synopsis, runtime. An episode announced without a date never made
    it to the calendar or the alerts. A date pushed into the future makes the
    alert pending again.
  - **[R3-M13]** Podcasts are refreshed daily from their RSS feed (no TMDB key
    needed). Episodes are recognised by name and date instead of their
    position in the feed, which shifted every number by one with each new
    episode.
  - **[R3-B11]** Telegram: one message per series ("8 new episodes", listing
    five and "and 3 more") instead of one per episode; episodes already watched
    are not announced; with several accounts, each alert says whose series it
    is; a `429` waits the `retry_after` Telegram asks for (up to 30 s) and
    retries once. Episodes that turn up in a refresh having aired in the last
    week are announced — before, an episode added the day it aired never was.
- **Third audit, second batch — isolation and access:**
  - **[R3-A2]** Renaming or merging a genre only changes *your* items. The
    genre row is shared vocabulary, and renaming it changed every account's
    catalog.
  - **[R3-M1]** CSRF: `Sec-Fetch-Site: same-site` is no longer enough on its own.
    "Site" ignores the port, so another app on the same server (`host:8003`)
    passed even with a foreign `Origin`; now `Origin`/`Referer` decide.
  - **[R3-M2]** The `Host` header is validated against DNS rebinding, which got
    past both CSRF and the 127.0.0.1 bind and could open a password-less
    account and read the catalog. IPs, single-word names, private TLDs
    (`.local`, `.lan`, `.home.arpa`, `.internal`…) and `*.ts.net` work with no
    setup. **A public domain of your own (reverse proxy) must be added to the
    new `ALLOWED_HOSTS`**; the 400 page says so.
  - **[R3-M3]** Brute-force brake on account passwords and HTTP Basic: five
    free failures, then a doubling wait (up to 15 min) per IP and account,
    during which scrypt isn't even run. New passwords need 8 characters
    (existing shorter ones keep working).
- **Third audit, first batch** (see `docs/AUDITORIA-3.md`):
  - **[R3-A1]** API keys (TMDB, RAWG, Google Books, Steam) and the Telegram
    token were written to the log on every *successful* request: `httpx` logs
    the full URL at INFO and the root logger was at INFO. Earlier fixes only
    covered the error path. `httpx`/`httpcore` now log at WARNING.
  - **[R3-M7]** Leaving "completed" now clears `completed_at`. A "Visto" pressed
    by mistake and undone kept counting in stats, best-of-the-year, home and
    the diary. (Introduced by the redesign's one-click status buttons.)
  - **[R3-M8]** Marking a series or podcast as completed marks its aired
    episodes as watched (without a date, so the diary isn't flooded today).
    Before, it stayed "completed" with 0/N watched.
  - **[R3-M5]** The two cover-batch endpoints under `/importar` answered without
    an open account and processed every account's catalog, renaming other
    people's titles. They now require an account and only touch its items.
  - **[R3-B4]** `/docs`, `/redoc` and `/openapi.json` are off: they published
    the route map without an account and outside HTTP Basic.
  - **[R3-B8]** `/actividad?mes=0001-01` and `?mes=9999-12` returned 500.
  - **[R3-A6]** Light theme: tertiary text, warning, positive and the rating
    number now pass WCAG AA (4.5:1) on every paper background; they were
    2.9-3.7:1. A test reads the tokens from `style.css` so a palette change
    that breaks it fails CI.
- Static files are served with a **content hash** in their URL
  (`style.css?v=…`) and cached for a year as `immutable`; unversioned requests
  are revalidated. Before, every page revalidated every asset, and after an
  update some browsers kept the old CSS with the new HTML.
- The podcast icon in the navigation was missing from the icon set and showed
  the generic alert icon instead.
- Searching inside the catalog kept every active filter except "Dónde": it now
  keeps that one too.
- About 150 lines of CSS and 16 icons inherited from the sister apps
  (budgets, voice input, CI dots, git icons) and never used here are gone;
  nine classes used by templates but never styled now are.

- **Accounts.** More than one person lives in the house, and until now they all
  shared one catalog: your partner's half-finished series sat in your "in
  progress", their ratings skewed your stats, and marking an episode watched was
  ambiguous about who watched it. Each account now has its own catalog —
  items, lists, stats, calendar, recommendations and imports are all scoped to
  whoever is signed in, and nothing is shared between accounts except the tag
  vocabulary, which is deliberate: tags are a shared language for the same
  library, not personal data. A password is optional, because the common case at
  home is entering with one click; when an account has one, it is genuinely
  required — choosing that account in the selector without the password does not
  open it, and no page reveals anything of its contents. Passwords are stored
  as `scrypt` hashes with a per-account salt and compared in constant time,
  never in the clear. The selector itself is the only page that doesn't need an
  account, and it shows names and padlocks only — never how many items anyone
  has. Existing installations keep everything they had: the migration creates a
  first account ("Yo", renameable in its settings) and assigns the whole
  existing catalog to it, so nothing disappears and nothing needs re-importing.
- **[N6]** Three more places to bring a catalog in from. **Letterboxd** and
  **Trakt** as CSV; **Steam** straight from its API, which is the only one of
  the three that doesn't export anything. Letterboxd's watchlist file has
  exactly the same columns as the watched one, so which is which is asked rather
  than guessed. From Trakt, a series arrives as *one* entry, not one per
  episode, with a note of how far you got — the actual episodes come from TMDB
  when enriching, and inventing empty ones just to tick them would be worse than
  saying so. Steam brings playtime and tags everything with platform "Steam",
  which is what makes "what have I got left on Steam?" work.
- **[N4]** Genres are a table now, not a comma-separated string. That string
  forced four bad things at once, and this fixes all four: filtering used
  `LIKE '%…%'`, so asking for "Acción" also dragged in "Acción y aventura",
  which is a different TMDB genre; the stats chart had to be counted in Python;
  knowing which genres existed meant reading every row and splitting it; and
  renaming one was impossible, so "Sci-Fi" and "Ciencia ficción" lived side by
  side forever, each filtering half of what it should. There's now a **Genres**
  page where renaming one changes it across every item at once — and renaming
  to a name that already exists **merges** the two, which is the case that
  actually comes up. The interface still speaks in commas, because that's how
  the six metadata APIs return them and how it's comfortable to type; only
  what's stored changed. The migration moves every existing genre into rows
  before dropping the column, normalizing exactly the way the app does, so
  saving an item afterwards doesn't create a duplicate of one that was already
  there.
- **[N5]** A diary. The yearly stats only mean something in December; this is
  the same thing during the year — "this week you watched four episodes of X,
  finished book Y and started game Z" — one month per page, because that's the
  unit you actually think in ("what did I do in March?"). Episodes watched on
  the same day of the same series collapse into one line ("5 episodes"): an
  afternoon of binging is five identical lines otherwise. It reads only dates
  that record a fact — `completed_at`, `watched_at`, and a new `started_at`
  — and deliberately not `updated_at`, which also changes when you fix a typo:
  a diary that says you started a book the day you corrected its title is worth
  less than one that admits it doesn't know. Nothing is backfilled for the same
  reason.
- **Dates in Spanish.** `strftime("%A")` returns whatever the process locale
  says, and the container's is the default one, so the calendar printed
  "Thursday 06 August 2026" — the only English text in the whole interface.
  Now day and month names come from the app rather than from the locale, which
  also avoids `setlocale`, a process-wide switch that would change how numbers
  are formatted everywhere else.
- **[N7]** Where you have each thing: Netflix, Kindle, Steam, the shelf in the
  living room. It answers a question that comes up for real — "what's still
  pending on Netflix before I cancel it?" — which until now you had to answer
  from memory, and nobody remembers two hundred pending items. It's free text on
  purpose: the list of services changes every year and every house has its own,
  so a closed table of platforms would age badly. The filter dropdown fills
  itself with whatever you've already typed, and only appears once you've typed
  something. The filter matches exactly rather than by substring, because
  "Movistar" would otherwise swallow "Movistar Plus+", which is a different
  subscription.
- **[N3]** "Because you liked…" on the home page. The app already knew what
  you'd finished, how you rated it, and which sagas, creators and genres it
  belonged to — it just never used any of it. Pending items are now ranked by
  affinity with what you've completed and shown with the reason ("from the same
  saga as «X»"), which is what makes the catalog useful for deciding what to do
  tonight rather than only for recording what you did. No APIs and no model: it
  reads what's already there. If there's nothing finished to infer from, the
  section doesn't appear rather than inventing affinities.
- **[N1]** Search inside your own catalog. Until now the only search box asked
  external APIs so you could *add* things — there was no way to find what you
  already had, which with a few thousand imported items meant paging through
  filters. The new field searches title, creator, genre and saga, matching each
  word anywhere among them, so "sanderson pozo" finds the book whose author is
  one and whose title is the other. It combines with every existing filter and
  survives paging, and it's a plain GET form, so it works without JavaScript and
  the search stays in the URL.
- **[MC-M12]** A `/estado` panel. "The episode alerts aren't arriving" could
  mean TMDB is down, the key is invalid, the Telegram token was revoked, the
  chat id is wrong, the job died, or there simply are no new episodes — and the
  only way to tell them apart was reading container logs. The panel shows each
  background job's last run and result, which metadata sources are configured
  (presence only, never the value), the schema revision, the latest backup, and
  the gaps in the data that explain things that look wrong. The daily backup job
  is now wrapped too: it previously ran unsupervised, so a backup that had been
  failing for weeks would only surface when you needed it.
- **[MC-A5]** Security headers on every response: `Content-Security-Policy`,
  `X-Content-Type-Options`, `Referrer-Policy`. `img-src` stays open to `https:`
  on purpose — cover art comes from six different metadata APIs and the field is
  editable by hand, so a domain allowlist would silently break covers from any
  new source. A test pins that choice so nobody tightens it by accident.

### Fixed

- **A new item could inherit a deleted one's genres.** SQLite reuses
  `media_items` ids when there's no AUTOINCREMENT (and there isn't), so a row
  left behind in a bridge table doesn't just sit there — it can come back
  attached to a different item. `list_items` and `media_item_tags` were already
  cleaned at startup for exactly this reason; `media_item_generos` arrived with
  the hazard intact and is now cleaned too. It showed up for real in a test,
  where an item created after a raw delete came back wearing the previous
  item's genres.
- **Statistics leaked across accounts.** When accounts were added,
  `/estadisticas` was scoped where it *listed* items — and stopped there. The
  aggregates kept summing everybody's catalog: counts by status and type,
  completions per month, the genre chart, the ratings histogram, decades, total
  hours, and watched episodes. Nine queries in one page. Nothing showed another
  person's titles, which is exactly why it survived: the test that existed only
  checked that a title didn't appear. A genre chart built from your partner's
  catalog says as much about them as a list of titles would. Every query on the
  page now goes through one account-scoped helper, and the tests assert the
  numbers rather than the absence of a string — with an unfixed build, six of
  the seven fail, one of them reading 92 hours instead of 2.
- **[MC-X2]** Every series or podcast card asked the database for its own
  episodes to print "12/180". Because that relationship is lazy, a catalog page
  with 24 series was 24 extra queries — and each one loaded *all* of that
  series' episodes to count two numbers. Measured on 24 series of 100 episodes:
  **24 queries and 2 400 rows, 29.7 ms → 2 queries and 24 rows, 8.1 ms**, with
  identical output. The counts are now aggregated in SQL and the "next episode"
  of every card comes out of a single window-function query. The worst case
  wasn't the catalog, which at least pages: it was a list view or "what fits in
  an hour", which walk the whole thing.
- **[MC-C1]** The `.env` file was read by a path relative to the process's
  working directory. Started from anywhere other than the repository root,
  pydantic-settings silently found nothing and the app came up with every
  default value — including `ENABLE_AUTH=false` and empty API keys — without
  raising anything. The path is now absolute, `/static` is mounted with a
  resolved path for the same reason, and starting without authentication now
  logs a warning naming the `.env` it tried to read.
- **[MC-C2]** The container published its port on `0.0.0.0`, and nothing stopped
  the app from starting with the factory `admin`/`changeme` credentials — so the
  whole catalog could be readable and writable by anyone on the network with no
  indication that it was. The port now binds to loopback by default and is
  opened deliberately with `MEDIA_BIND`, and with `ENABLE_AUTH=true` the app
  refuses to start while `AUTH_PASSWORD` is the factory value or shorter than 8
  characters.

  **Upgrading:** if you reach this app from another machine, set
  `MEDIA_BIND=0.0.0.0` (behind a reverse proxy or a VPN) or the address of the
  specific interface you want to serve, and turn `ENABLE_AUTH` on.
- **[MC-C3]** A failed Google Books request wrote `GOOGLE_BOOKS_API_KEY` to the
  logs in the clear. The project has a module written specifically against this
  (`_logging_utils`), and the file even imports it — but the main handler used
  `logger.exception`, which dumps the raw exception, and that exception's
  message is the full request URL, key included. Now logged with `log_fallo_api`
  like everywhere else. Covered for TMDB and RAWG too, as a regression.
- **[MC-A7]** `.gitignore` had ten lines and `.dockerignore` five, so a stray
  virtualenv in the working tree (`.venv/` didn't match `.venv-audit/`) was one
  `git add -A` away from putting thousands of files and compiled binaries into
  the history, and was being uploaded to the Docker daemon on every build. Both
  files now cover virtualenvs, tool caches and database sidecar files, with the
  reasoning written down. Verified that none of it ever reached the history.
- **[MC-A1]** Paging past the first page dropped the active filter when the
  genre contained an `&` — `Sci-Fi & Fantasy` and `Action & Adventure` are real
  TMDB genres, and the pagination links were built by string concatenation with
  no URL encoding, so the `&` split the parameter in two. The links now go
  through `build_qs`, the same helper the filter buttons already used four lines
  above. Filter buttons still reset to page 1, which is the behaviour the helper
  exists to protect.
- **[MC-A4]** Telegram alerts were sent with `parse_mode: HTML` and titles
  interpolated raw, so anything called `Marley & Me` or `Will & Grace` came back
  as `400 Bad Request` — and the episode was marked as notified anyway, because
  the flag was set without checking whether the send worked. That alert was lost
  permanently and never retried. Titles and episode names are now escaped, the
  flag is only set on a successful send, and the bot token no longer reaches the
  logs (it travels in the URL path, and the failure was logged with the raw
  exception).
- **[MC-M6]** Deleting an item left dead rows in `list_items`: the relationship
  was declared only on the `Lista` side, so SQLAlchemy didn't know they existed
  from the item's side, and SQLite doesn't enforce foreign keys unless
  `PRAGMA foreign_keys=ON` (which this app doesn't set). Because SQLite reuses
  ids, a newly added item could inherit the deleted one's list memberships —
  a visible and very confusing bug. The inverse relationship is now declared,
  and startup sweeps any dead rows an existing database already carries.
- **[MC-M11]** `cover_url` was stored straight from the form without checking
  the URL scheme, and it ends up in an `<img src>`. Not exploitable today —
  Jinja escapes the attribute and `javascript:` doesn't run in an image source —
  but the field is hand-editable and auto-filled from six APIs, so the day it
  appears in an `<a href>` it becomes an XSS, and this is where the value is
  written. Only absolute `http(s)` URLs are accepted now.

- **[MC-M1]** The schema had exactly one declared index while the app filtered
  or sorted on nine columns without one, so the home page's eight status queries
  were eight full table scans per visit. Six indexes are now created at startup,
  chosen by measuring `EXPLAIN QUERY PLAN` against a copy of a real database
  rather than by guessing: six of eight representative queries go from `SCAN` to
  `SEARCH … USING INDEX`, and the catalog's default sort no longer needs a temp
  B-tree. `cover_url` was measured and deliberately left unindexed.
- **[MC-A2]** The IMDb CSV importer ran one `SELECT` per row to check for
  duplicates. A "Your Ratings" export can easily be 2 000–5 000 rows, so that
  was thousands of sequential queries inside a single HTTP request — long enough
  for a reverse proxy in front to time out. The existing ids are now preloaded
  once, the same way the Goodreads and Backloggd importers already did it.
  Measured: 202 read queries for a 200-row file, now 2.
- **[MC-A8]** The one-off v2 column backfill ran in full on *every* startup —
  its docstring said "once", but what was idempotent was the result, not the
  execution. One of its two queries is a `LIKE '%…%'` over a Text column, which
  can't use an index at all, so a large catalog paid for a full scan plus a
  substring search per row on every `docker compose restart`, before the
  healthcheck could even answer. It's now recorded as done in a small `app_meta`
  table — which is also the first step towards knowing what schema version a
  database is on.
- **[MC-M9]** The episode-alert job issued one extra query per episode: its
  `join` filtered but didn't load the relationship, so every title read hit the
  database again. Measured: 21 queries for 20 pending episodes, now 2.
- **[MC-M5]** The home page loaded every pending item — full rows, `overview`
  Text column and all — in order to sort them in Python and show twelve. Same
  for the "coming up" strip, which fetched every future episode and every dated
  wishlist entry to show six. Sorting and limiting now happen in SQL.
  `/calendario` still fetches everything, because that view genuinely needs it.
- **[MC-A3]** There were two "fill in missing covers" endpoints doing the same
  work and only one of them had been fixed: the import page's still ran the
  whole batch inside the HTTP request — 21 seconds at minimum, minutes with slow
  APIs — and didn't check whether a batch was already running, so it could be
  started alongside the other one and burn twice the free API quota. Both now
  share one lock and run in the background. The import page also gained a status
  strip that refreshes itself, so you can finally tell when a batch has
  finished; the old message said "come back in a minute and reload".
- **[MC-A9]** Adding an item made its metadata HTTP calls inside the POST. For a
  TMDB series that's one details call plus **one call per season** — 37 requests
  in a row for a 36-season show, each with a 10 second timeout, with the browser
  waiting. If a proxy timed out first you saw an error while the work carried on
  behind it and the final commit never ran, leaving the item created but without
  episodes. Enrichment now runs in the background, and seasons are fetched in
  parallel. Measured on a real 39-season series: the response takes 186 ms and
  885 episodes arrive afterwards.
- **[MC-M8]** The daily series refresh re-fetched *every* season of *every*
  followed series, including ones that finished years ago and will never change:
  with 30 series averaging 5 seasons that's 180 sequential requests, up to half
  an hour of job. It now asks only for seasons that can still bring news, runs
  four series at a time, and commits per series so a failure halfway through
  doesn't discard the work already done. The job also declares
  `max_instances=1`, so a container restart can no longer overlap two runs.
- **[MC-M7]** Saving an item queried the database once per tag, and tags were
  never deleted: removing the last "documentary" from every item left the row
  behind forever, so the table only ever grew and any future tag cloud or
  autocomplete would offer tags nobody uses. One query now, and unused tags are
  swept after each save.
- **[MC-M10]** The stats page's "collection by decade" chart pulled one row per
  catalog item into Python just to count them. SQLite groups them now. Genres
  still aggregate in Python because `genres` is a comma-separated string rather
  than a relation — that's the underlying problem, and normalising it is its own
  piece of work.

- **[MC-M4]** Real database migrations, with Alembic. The old `ensure_columns`
  could only ever `ADD COLUMN` — no indexes, no type changes, and no record of
  what version a database was on. It survives only to reconcile a pre-Alembic
  database, which `init_db` now detects, completes and stamps automatically
  before migrating. Migrations run in the container entrypoint before uvicorn
  starts, not inside the app: `alembic upgrade` there could sit waiting on a
  SQLite lock and hang startup without saying why.
- **[MC-M4]** `/salud` now answers 503 when the schema is out of date or a probe
  query fails, so Docker marks the container unhealthy instead of accepting a
  live process that returns 500 on every page.

- **[MC-M20]** CI now runs `pip-audit` on every push, and Dependabot proposes
  dependency updates weekly (grouped into one PR, majors separately). Neither
  existed, which is how the app ended up shipping 19 known vulnerabilities
  without anyone noticing.
- **[MC-B10]** The container smoke test only curled `/salud`. It now waits for
  Docker's own healthcheck to report healthy and then requests all 18 GET
  routes, failing on anything that isn't a 200 — a missing column leaves the
  process alive and answering while every page returns 500, and only asking for
  the pages catches that. A test keeps the route list in step with the app.

### Security

- **[MC-B8/N8]** The container ran with a writable filesystem and the default
  capability set. It now runs `read_only`, with every capability dropped and
  `no-new-privileges`, so code execution inside it can't leave anything behind
  in the image. Three capabilities are kept, and each is there for a reason:
  `CHOWN`, `SETUID` and `SETGID`, which the entrypoint needs to fix ownership of
  `/data` and drop privileges before starting the app — with `cap_drop: [ALL]`
  alone the container doesn't start at all. `/tmp` is a tmpfs, and that one is
  load-bearing rather than decorative: uploads above 1 MB spill to a temporary
  file, so without a writable `/tmp` importing a 2.3 MB CSV returns a bare 400
  and leaves nothing in the log to explain it. CI now starts the container with
  these same options — including the awkward path, a volume whose database
  belongs to root from when the image ran as root — and uploads a real CSV.
- **[MC-X3]** Updated dependencies carrying **19 known vulnerabilities**: Jinja2
  3.1.4, python-multipart 0.0.12 and Starlette 0.38.6 (pulled in by FastAPI
  0.115.0). Found by running `pip-audit` for the first time. `pip-audit` now
  reports nothing.

### Changed

- **[MC-B7]** The catalog's sort keys go in the URL and mixed accented with
  unaccented (`añadido` and `año` next to `alfabetico`), so half of them had to
  be percent-encoded to be typed or copied. They're all ASCII now (`anadido`,
  `anio`). Old links keep working and keep sorting the same: the previous keys
  are aliased rather than dropped, because a bookmark with `?orden=año` would
  otherwise fall back to the default sort silently, which looks like the app
  ignoring you.
- **[MC-B11]** Ruff had `E501` disabled entirely with the reason "we don't want
  noise from the templates" — but ruff never looks at templates. What it was
  really hiding was 17 genuinely long lines, most of them route signatures with
  four dependencies in a row. Those are wrapped and the check is back on.
- **[MC-B6]** `EPISODIC_TYPES` renamed to `TIPOS_EPISODICOS`: it was the one
  domain constant left in English.
- **[MC-B9]** The entrypoint's `chown -R /data` on every start is O(number of
  files). It's a handful today, so it stays — with a note about when it stops
  being cheap and what to do then, so the next person doesn't have to rediscover
  the reasoning.
- **[MC-M13]** Cover enrichment committed once at the end of a batch that takes
  anywhere from 21 seconds to several minutes, so a restart halfway through
  discarded the 29 covers already found — along with the API quota spent finding
  them. It commits per item now, and each item is wrapped individually: a
  failure enriching one no longer aborts the whole batch.
- **[MC-M14]** Google Books was called impersonating Chrome 120's user agent
  against a public, documented API that doesn't require it. It now identifies
  itself the way `wikipedia_covers.py` already did. `hltb.py` still spoofs, and
  that stays — it has no public API and the module says so.
- **[MC-M15]** The lists page injected an `item_count` attribute onto ORM
  objects, which isn't in the model: a `db.refresh()` or a session expiry would
  drop it silently, and after [MC-M16] that would break the page instead. It
  also did one `COUNT` per automatic list where one grouped query does.
- **[MC-M17]** `import re` and `import time` moved out of function bodies, and
  the title-cleaning regex — written twice in each of two places, inside a
  nested function called once per candidate — is compiled once at module level.
- **[MC-M2]** `list_catalog` was 210 lines mixing query building, translation
  and presentation, in the largest file in the project. The duration filter's
  ranges were hardcoded twice — once to filter and once to label the dropdown,
  40 lines apart — so changing "< 150 págs" meant editing two places and hoping.
  Ranges and labels now live together in `catalogo_config.py`, the queries moved
  to `services/catalogo.py`, and the route is a 60-line orchestrator.
- **[MC-M3]** Status labels ("Por leer", "Viendo", "Lo quiero ver"…) lived in
  two places: five dictionaries in the catalog router and the same mapping again
  in the card template as a 13-level nested ternary. They had already drifted —
  the template's copy was missing `wishlist`, so an item you wanted showed as
  "Wishlist" on its card and "Lo quiero ver" in the filter dropdown. One table
  now, in `catalogo_config.py`, read by both.
- **[MC-M16]** Templates now use `StrictUndefined`: a variable the route forgot
  to pass raises instead of rendering empty. With the default, `Undefined` is
  falsy, so an `{% if %}` over it quietly skips the whole block — a bug that can
  sit unnoticed for months. Turning it on immediately found one: if seeding the
  automatic lists ever failed, the home page's four counters rendered links to
  `/listas/` that looked exactly like working ones. They now render as plain
  numbers when there's no list to point at.

- **[MC-A6]** The CSRF origin check used to fail *open*: a state-changing
  request carrying neither `Sec-Fetch-Site` nor `Origin` was let through on
  purpose, so as not to break non-browser clients. It now fails closed and also
  accepts `Referer` as a fallback. A browser always sends at least one of the
  three on a POST, so the open case only ever helped scripts — which can add a
  header in one line — while leaving the door open to old webviews.

  **Upgrading:** if you POST to this app from a script, send an `Origin` or
  `Referer` header. If you reach the app under a name your reverse proxy
  doesn't set as `Host`, list it in the new `TRUSTED_ORIGINS`.

## [1.0.0] — 2026-08-03

First tagged release. The project existed and worked before this point, but
had no version discipline (no tags, no release notes) — this is where that
starts. Everything below shipped since the [initial technical
audit](docs/AUDITORIA.md), which is the closest thing to a "0.x" baseline.

### Added

- Standalone deployment: its own `docker-compose.yml`, project name, and
  named Docker volume, independent of any other app on the same host.
- A real `pytest` test suite, actually run in CI (previously CI only compiled
  the code and smoke-tested `/salud`).
- A language selector (ES/EN) for book search/cover-matching, so a Spanish
  edition doesn't come back with an English cover or title.
- HTTP Basic auth is now paired with lightweight CSRF protection
  (`Sec-Fetch-Site`/`Origin` checks) on every write route.
- A full visual redesign, "Archivo vintage": light and dark themes (dark by
  default, manual toggle, remembered per browser), aged-paper/leather-brown
  palette, serif titles, ratings as a stamped circular seal on the cover
  instead of a text line, bigger cover art, and the catalog's four filters
  (status/genre/duration/sort) collapsed into single-row dropdowns instead
  of a wall of always-open buttons.
- Four automatic, always-up-to-date list views (In progress / Pending /
  Completed / Wishlist) reachable from the home page and from the Lists tab
  — membership is computed live from each item's status, not stored, so an
  item moves in and out on its own as you update it.

### Fixed

- **Data loss / silent corruption**: renaming an item to match search results
  could silently collapse a saga's items into one (e.g. "Harry Potter and
  the Order of the Phoenix" losing its full title to a plain "Harry
  Potter"); movie/podcast duration mixups; the "search covers in background"
  progress counter; `completed_at` not being set when an item is added
  already completed instead of transitioning into it; duplicate rows on
  repeated IMDb CSV imports.
- **Wrong or unrelated covers**: a title/language match no longer accepts
  the first API result blindly — same-language, same-title candidates are
  now tie-broken by publication year, and a Wikipedia-sourced cover is
  rejected if the page's own text never mentions the item's author (fixes
  cases like *Seda* by Alessandro Baricco pulling in an unrelated "silk
  fabric" image).
- **Security**: a stored-XSS opening via an overridden `tojson` filter, an
  open redirect via the `Referer` header, third-party API keys leaking into
  application logs on request failure, and a blind SSRF via a
  user-suppliable podcast RSS URL (now resolved and checked against
  private/loopback/link-local ranges before the request goes out).
- **Visual bugs**: a literal "None" showing up in a few places, duplicate
  "special" episodes, a genre filter whose `%`/`_` wasn't escaped for SQL
  `LIKE` (so `?genero=%` returned the entire catalog), and out-of-range
  ratings silently corrupting the stats histogram.
- **Robustness**: a Google Books network failure returning a raw 500
  instead of "no results"; an N+1 query pattern on the stats page; batch
  cover enrichment moved off the request thread so it no longer risks a
  reverse-proxy timeout on a large catalog; capped file-upload size on CSV
  import; the container now runs as a non-root user and declares a
  `HEALTHCHECK`; `docker compose up` no longer aborts if `.env` was never
  created (every setting has a default).

See [docs/AUDITORIA.md](docs/AUDITORIA.md) for the original audit these
fixes trace back to, and the closed pull requests for the rest of the detail.
