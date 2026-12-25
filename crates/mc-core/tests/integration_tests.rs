use mc_core::auth::{auto_single_user, hash_password, verify_password};
use mc_core::db::Database;
use mc_core::domain::{compute_activity_stats, generate_ical, recommend_local};
use mc_core::duplicates::{find_duplicates, merge_items};
use mc_core::exports::{export_csv_utf8_bom, export_json_v2};
use mc_core::imports::{
    import_games_csv, import_goodreads_csv, import_imdb_csv, import_json_backup,
    import_letterboxd_zip, import_opml_podcasts,
};
use mc_core::migrations::migrate;
use mc_core::models::{MediaStatus, MediaType, Priority};
use mc_core::repo::{
    add_book_quote, add_consumo, add_item_to_lista, add_reading_session, compute_episode_stats,
    create_item, create_lista, create_usuario, enrich_item, get_external_ids, get_item_by_id,
    list_consumos, list_listas, toggle_episode_watched, upsert_annual_goal, upsert_episodes,
    NewMediaItem,
};
use mc_core::sync::{apply_sync_delta, export_sync_delta};
use rusqlite::Connection;
use std::io::{Cursor, Write};
use std::path::Path;
use std::process::Command;

#[test]
fn migrates_real_prod_snapshot_copy_losslessly() {
    let src =
        Path::new("/home/pablors/.gemini/antigravity-cli/scratch/prod-snapshot/media-prod-copy.db");
    assert!(src.exists(), "prod snapshot copy must exist");

    let tmp = tempfile::tempdir().unwrap();
    let db_copy = tmp.path().join("media-test.db");
    let backups_dir = tmp.path().join("backups");
    std::fs::copy(src, &db_copy).unwrap();

    let db = Database::open(&db_copy, Some(&backups_dir)).unwrap();
    assert!(backups_dir.join("media-pre-v2.db").exists());
    assert_eq!(db.integrity_check().unwrap(), "ok");

    db.with_conn(|conn| {
        let count = |table: &str| -> i64 {
            conn.query_row(&format!("SELECT COUNT(*) FROM {table}"), [], |r| r.get(0))
                .unwrap()
        };
        assert_eq!(count("usuarios"), 1);
        assert_eq!(count("media_items"), 215);
        assert_eq!(count("episodes"), 2758);
        assert_eq!(count("listas"), 4);
        assert_eq!(count("generos"), 24);
        assert_eq!(count("tags"), 0);

        let rated_100: i64 = conn.query_row(
            "SELECT COUNT(*) FROM media_items WHERE rating_100 IS NOT NULL",
            [],
            |r| r.get(0),
        )?;
        assert_eq!(rated_100, 104);

        let ext_ids_count = count("external_ids");
        assert_eq!(
            ext_ids_count, 126,
            "72 imdb + 48 tmdb + 3 itunes + 3 openlibrary (89 goodreads have NULL external_id)"
        );

        let consumos_count = count("consumos");
        assert_eq!(consumos_count, 96);

        let user = auto_single_user(conn)?.expect("Pablo should auto-login");
        assert_eq!(user.nombre, "Pablo");
        assert!(!user.has_password);
        let token = user.webhook_token.expect("webhook_token generated");
        assert_eq!(token.len(), 32);

        // Idempotencia: re-migrar no cambia nada
        migrate(conn, Some(&backups_dir))?;
        assert_eq!(count("media_items"), 215);
        assert_eq!(count("consumos"), 96);
        assert_eq!(count("external_ids"), ext_ids_count);
        Ok(())
    })
    .unwrap();
}

#[test]
fn migrates_synthetic_v100_schema() {
    let conn = Connection::open_in_memory().unwrap();
    conn.execute_batch(
        r#"
        CREATE TABLE usuarios (
            id INTEGER PRIMARY KEY,
            nombre VARCHAR(60) NOT NULL UNIQUE,
            password_hash VARCHAR(255),
            created_at DATETIME NOT NULL
        );
        INSERT INTO usuarios (id, nombre, password_hash, created_at) VALUES (1, 'Ana', NULL, '2025-01-01 00:00:00');
        CREATE TABLE media_items (
            id INTEGER PRIMARY KEY,
            media_type VARCHAR(10) NOT NULL,
            title VARCHAR(255) NOT NULL,
            external_id VARCHAR(60),
            external_source VARCHAR(20),
            cover_url VARCHAR(500),
            year INTEGER,
            creator VARCHAR(255),
            overview TEXT NOT NULL DEFAULT '',
            status VARCHAR(11) NOT NULL DEFAULT 'pendiente',
            rating INTEGER,
            notes TEXT NOT NULL DEFAULT '',
            progress_current FLOAT,
            progress_total FLOAT,
            progress_unit VARCHAR(30),
            completed_at DATE,
            created_at DATETIME NOT NULL DEFAULT '2025-01-01 00:00:00',
            updated_at DATETIME NOT NULL DEFAULT '2025-01-01 00:00:00'
        );
        INSERT INTO media_items (id, media_type, title, external_source, external_id, status, rating, completed_at)
        VALUES (1, 'pelicula', 'Inception', 'imdb', 'imdb:tt1375666', 'completado', 9, '2025-02-01');
        INSERT INTO media_items (id, media_type, title, external_source, external_id, status, rating)
        VALUES (2, 'videojuego', 'Portal 2', 'steam', '620', 'completado', 10);
        CREATE TABLE episodes (
            id INTEGER PRIMARY KEY,
            item_id INTEGER NOT NULL,
            season_number INTEGER NOT NULL,
            episode_number INTEGER NOT NULL,
            name VARCHAR(255),
            overview TEXT NOT NULL DEFAULT '',
            air_date DATE,
            runtime_minutes INTEGER,
            watched BOOLEAN NOT NULL DEFAULT 0,
            watched_at DATE,
            UNIQUE(item_id, season_number, episode_number)
        );
        CREATE TABLE listas (
            id INTEGER PRIMARY KEY,
            name VARCHAR(100) NOT NULL,
            created_at DATETIME NOT NULL DEFAULT '2025-01-01 00:00:00'
        );
        CREATE TABLE list_items (
            list_id INTEGER NOT NULL,
            media_item_id INTEGER NOT NULL,
            PRIMARY KEY (list_id, media_item_id)
        );
        CREATE TABLE generos (id INTEGER PRIMARY KEY, nombre VARCHAR(80) NOT NULL UNIQUE);
        CREATE TABLE tags (id INTEGER PRIMARY KEY, name VARCHAR(50) NOT NULL UNIQUE);
        CREATE TABLE media_item_generos (media_item_id INTEGER NOT NULL, genero_id INTEGER NOT NULL, PRIMARY KEY (media_item_id, genero_id));
        CREATE TABLE media_item_tags (media_item_id INTEGER NOT NULL, tag_id INTEGER NOT NULL, PRIMARY KEY (media_item_id, tag_id));
        "#,
    )
    .unwrap();

    migrate(&conn, None).unwrap();
    let eids = get_external_ids(&conn, 1).unwrap();
    assert_eq!(eids.len(), 1);
    assert_eq!(eids[0].source, "imdb");
    assert_eq!(eids[0].external_id, "tt1375666");

    let r100: i64 = conn
        .query_row("SELECT rating_100 FROM media_items WHERE id = 1", [], |r| {
            r.get(0)
        })
        .unwrap();
    assert_eq!(r100, 90);
    assert_eq!(list_consumos(&conn, 1).unwrap().len(), 1);
}

#[test]
fn scrypt_compatible_with_python_hashlib() {
    let py_out = Command::new("python3")
        .args([
            "-c",
            "import hashlib, secrets; s=secrets.token_bytes(16); d=hashlib.scrypt(b'claveSegura2026!', salt=s, n=16384, r=8, p=1, dklen=64); print(f'scrypt${s.hex()}${d.hex()}')",
        ])
        .output()
        .unwrap();
    assert!(py_out.status.success());
    let py_hash = String::from_utf8(py_out.stdout).unwrap().trim().to_string();

    assert!(verify_password("claveSegura2026!", Some(&py_hash)));
    assert!(!verify_password("otraClave!", Some(&py_hash)));
    assert!(!verify_password("claveSegura2026!", None));

    let rust_hash = hash_password("miPasswordRust99").unwrap();
    assert!(rust_hash.starts_with("scrypt$"));
    assert!(verify_password("miPasswordRust99", Some(&rust_hash)));
}

#[test]
fn letterboxd_zip_and_csv_importers() {
    let db = Database::open_in_memory().unwrap();
    db.with_conn(|conn| {
        let user = create_usuario(conn, "Tester", None)?;

        let mut buf = Cursor::new(Vec::new());
        {
            let mut z = zip::ZipWriter::new(&mut buf);
            let opts = zip::write::SimpleFileOptions::default();
            z.start_file("watched.csv", opts).unwrap();
            z.write_all(b"Date,Name,Year,Letterboxd URI\n2024-01-01,Blade Runner,1982,https://boxd.it/1\n").unwrap();
            z.start_file("ratings.csv", opts).unwrap();
            z.write_all(b"Date,Name,Year,Letterboxd URI,Rating\n2024-01-01,Blade Runner,1982,https://boxd.it/1,4.5\n").unwrap();
            z.start_file("diary.csv", opts).unwrap();
            z.write_all(b"Date,Name,Year,Letterboxd URI,Rating,Rewatch,Tags,Watched Date\n2024-06-10,Blade Runner,1982,https://boxd.it/1,5,Yes,,2024-06-09\n").unwrap();
            z.start_file("reviews.csv", opts).unwrap();
            z.write_all(b"Date,Name,Year,Letterboxd URI,Rating,Rewatch,Review,Tags,Watched Date\n2024-06-10,Blade Runner,1982,https://boxd.it/1,5,Yes,Obra maestra,,2024-06-09\n").unwrap();
            z.start_file("watchlist.csv", opts).unwrap();
            z.write_all(b"Date,Name,Year,Letterboxd URI\n2024-02-01,Arrival,2016,https://boxd.it/2\n").unwrap();
            z.start_file("lists/sci-fi-top.csv", opts).unwrap();
            z.write_all(b"Letterboxd list exporter v7\n\nPosition,Name,Year,URL,Description\n1,Blade Runner,1982,https://boxd.it/1,Clasico\n").unwrap();
            z.finish().unwrap();
        }
        let rep = import_letterboxd_zip(conn, user.id, buf.get_ref())?;
        assert_eq!(rep.created, 2);
        let listas = list_listas(conn, user.id)?;
        assert_eq!(listas.len(), 1);
        assert_eq!(listas[0].item_count, 1);

        let gr = b"Book Id,Title,Author,ISBN13,My Rating,Publisher,Binding,Number of Pages,Year Published,Date Read,Bookshelves,Exclusive Shelf,My Review,Read Count\n123,Dune,Frank Herbert,=\"9780441172719\",5,Ace,Hardcover,658,1965,2024/03/15,\"scifi, favorite\",read,Increible,2\n";
        assert_eq!(import_goodreads_csv(conn, user.id, gr)?.created, 1);

        let imdb = b"Const,Your Rating,Title,Title Type,IMDb Rating,Runtime (mins),Year,Genres,Directors\ntt0111161,10,The Shawshank Redemption,movie,9.3,142,1994,\"Drama\",Frank Darabont\n";
        assert_eq!(import_imdb_csv(conn, user.id, imdb)?.created, 1);

        let games = b"Title,Release Year,Developer,Platform,Store,Playtime,Status,Rating,Review\nHades,2020,Supergiant Games,PC,Steam,45.5,completed,5,Genial\n";
        assert_eq!(import_games_csv(conn, user.id, games)?.created, 1);

        let opml = r#"<opml version="2.0"><body><outline text="TechPod" xmlUrl="https://example.com/feed.xml"/></body></opml>"#;
        assert_eq!(import_opml_podcasts(conn, user.id, opml)?.created, 1);

        let csv_out = export_csv_utf8_bom(conn, user.id, None)?;
        assert!(csv_out.starts_with('\u{FEFF}'));
        assert!(csv_out.contains("Blade Runner"));
        Ok(())
    })
    .unwrap();
}

#[test]
fn json_roundtrip_duplicates_merge_episodes_ical_and_sync() {
    let db1 = Database::open_in_memory().unwrap();
    let backup_json = db1
        .with_conn(|conn| {
            let u = create_usuario(conn, "Pablo", None)?;
            let show = create_item(
                conn,
                u.id,
                &NewMediaItem {
                    media_type: Some(MediaType::Serie),
                    title: "Severance".into(),
                    status: Some(MediaStatus::EnProgreso),
                    airing_status: Some("airing".into()),
                    generos: vec!["Sci-Fi".into(), "Thriller".into()],
                    priority: Some(Priority::Alta),
                    ..Default::default()
                },
            )?;
            upsert_episodes(
                conn,
                show.id,
                &[
                    mc_core::models::EpisodeData {
                        season_number: 0,
                        episode_number: 1,
                        name: Some("Special".into()),
                        overview: String::new(),
                        air_date: Some("2022-01-01".into()),
                        runtime_minutes: Some(30),
                        audio_url: None,
                    },
                    mc_core::models::EpisodeData {
                        season_number: 1,
                        episode_number: 1,
                        name: Some("Good News About Hell".into()),
                        overview: String::new(),
                        air_date: Some("2022-02-18".into()),
                        runtime_minutes: Some(57),
                        audio_url: None,
                    },
                    mc_core::models::EpisodeData {
                        season_number: 2,
                        episode_number: 1,
                        name: Some("Future Ep".into()),
                        overview: String::new(),
                        air_date: Some("2099-05-01".into()),
                        runtime_minutes: Some(50),
                        audio_url: None,
                    },
                ],
            )?;
            let stats = compute_episode_stats(conn, show.id, false)?;
            assert_eq!(stats.total, 2, "season 0 excluded by default");
            let ep1_id: i64 = conn.query_row(
                "SELECT id FROM episodes WHERE item_id = ?1 AND season_number = 1 AND episode_number = 1",
                rusqlite::params![show.id],
                |r| r.get(0),
            )?;
            toggle_episode_watched(conn, u.id, ep1_id, true)?;
            let reloaded = get_item_by_id(conn, u.id, show.id)?.unwrap();
            assert_eq!(reloaded.status, MediaStatus::AlDia);

            // Enriquecimiento nunca sobrescribe title por defecto
            let enriched = enrich_item(
                conn,
                u.id,
                show.id,
                &mc_core::models::ProviderDetails {
                    source: "tvmaze".into(),
                    external_id: "44933".into(),
                    title: Some("Título Distinto".into()),
                    ..Default::default()
                },
                false,
            )?;
            assert_eq!(enriched.title, "Severance");
            assert!(enriched.external_ids.iter().any(|e| e.source == "tvmaze"));

            let book = create_item(
                conn,
                u.id,
                &NewMediaItem {
                    media_type: Some(MediaType::Libro),
                    title: "El Hobbit".into(),
                    status: Some(MediaStatus::Completado),
                    rating_100: Some(90),
                    notes: "Nota original".into(),
                    ..Default::default()
                },
            )?;
            let dup = create_item(
                conn,
                u.id,
                &NewMediaItem {
                    media_type: Some(MediaType::Libro),
                    title: "el hobbit!".into(),
                    status: Some(MediaStatus::Completado),
                    notes: "Nota extra".into(),
                    review: "Gran lectura".into(),
                    ..Default::default()
                },
            )?;
            add_book_quote(conn, dup.id, Some(42), Some("Cap 1"), "En un agujero en el suelo...", "")?;
            add_consumo(conn, dup.id, None, Some("2025-01-10"), Some(95), "Relectura", None)?;
            add_reading_session(conn, dup.id, "2025-01-05", Some(30), Some(45), "")?;

            let dups = find_duplicates(conn, u.id)?;
            assert!(!dups.is_empty());
            let merged = merge_items(conn, u.id, book.id, dup.id)?;
            assert!(merged.notes.contains("Nota original"));
            assert!(merged.notes.contains("Nota extra"));
            assert_eq!(merged.review, "Gran lectura");
            assert_eq!(list_consumos(conn, book.id)?.len(), 1);

            let lista = create_lista(conn, u.id, "Top", "Favoritos", true, false, None)?;
            add_item_to_lista(conn, lista.id, book.id, "#1")?;
            upsert_annual_goal(conn, u.id, 2026, "libro", 12)?;

            let ics = generate_ical(conn, u.id, "Mi Calendario")?;
            assert!(ics.contains("BEGIN:VCALENDAR"));
            assert!(ics.contains("Future Ep"));

            let recs = recommend_local(conn, u.id, 5)?;
            assert!(!recs.is_empty());
            let act = compute_activity_stats(conn, u.id, 2026, None)?;
            assert_eq!(act.heatmap_365.len(), 365);

            export_json_v2(conn, u.id)
        })
        .unwrap();

    // Restore round-trip into a brand new DB
    let db2 = Database::open_in_memory().unwrap();
    db2.with_conn(|conn| {
        let u2 = create_usuario(conn, "Restored", None)?;
        let rep = import_json_backup(conn, u2.id, &backup_json)?;
        assert_eq!(rep.created, 2);
        let listas = list_listas(conn, u2.id)?;
        assert_eq!(listas.len(), 1);
        assert_eq!(listas[0].item_count, 1);

        // Sync delta test
        let delta = export_sync_delta(conn, u2.id, None, "node-a")?;
        let db3 = Database::open_in_memory().unwrap();
        db3.with_conn(|c3| {
            let u3 = create_usuario(c3, "SyncUser", None)?;
            let (created, _updated) = apply_sync_delta(c3, u3.id, &delta)?;
            assert_eq!(created, 2);
            Ok(())
        })?;
        Ok(())
    })
    .unwrap();
}
