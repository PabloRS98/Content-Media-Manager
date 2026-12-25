#[cfg(not(feature = "gui"))]
#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    use mc_core::config::BootstrapConfig;
    use mc_desktop::{launcher, updater, APP_NAME, APP_VERSION};
    use tracing_subscriber::{layer::SubscriberExt, util::SubscriberInitExt};

    tracing_subscriber::registry()
        .with(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| "info,mc_desktop=info,mc_server=info,mc_core=info".into()),
        )
        .with(tracing_subscriber::fmt::layer())
        .init();

    let args: Vec<String> = std::env::args().collect();
    let bootstrap = BootstrapConfig::load();

    if args.iter().any(|a| a == "--print-config") {
        println!("{}", serde_json::to_string_pretty(&bootstrap)?);
        return Ok(());
    }

    if args.iter().any(|a| a == "--check-update") {
        let info = updater::check_for_updates(APP_VERSION).await?;
        println!("{}", serde_json::to_string_pretty(&info)?);
        return Ok(());
    }

    let target = launcher::start_from_bootstrap(&bootstrap).await?;
    println!("{APP_NAME} v{APP_VERSION} (headless) disponible en {}", target.url());

    if let launcher::LaunchTarget::LocalServer { db, .. } = &target {
        let enabled = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(
            bootstrap.game_tracker_enabled,
        ));
        let _tracker = mc_desktop::game_tracker::spawn_game_tracker(
            db.clone(),
            std::time::Duration::from_secs(60),
            enabled,
        );
    }

    tokio::signal::ctrl_c().await?;
    target.shutdown().await;
    Ok(())
}

#[cfg(feature = "gui")]
fn main() {
    use mc_core::config::BootstrapConfig;
    use mc_desktop::{game_tracker, launcher, tray, updater, APP_NAME, APP_VERSION};
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::{Arc, RwLock};
    use std::time::Duration;
    use tauri::menu::{CheckMenuItem, Menu, MenuItem, PredefinedMenuItem};
    use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
    use tauri::{Manager, WindowEvent};
    use tauri_plugin_autostart::ManagerExt as AutostartExt;
    use tauri_plugin_dialog::DialogExt;
    use tauri_plugin_notification::NotificationExt;

    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| "info,mc_desktop=info,mc_server=info,mc_core=info".into()),
        )
        .init();

    let bootstrap = BootstrapConfig::load();
    let rt = tokio::runtime::Runtime::new().expect("tokio runtime");
    let target = rt
        .block_on(launcher::start_from_bootstrap(&bootstrap))
        .expect("Failed to start Media Catalog backend");

    let base_url = target.url().to_string();
    let minimize_flag = Arc::new(AtomicBool::new(bootstrap.minimize_to_tray));
    let tracker_flag = Arc::new(AtomicBool::new(bootstrap.game_tracker_enabled));
    let bootstrap_state = Arc::new(RwLock::new(bootstrap.clone()));

    if let launcher::LaunchTarget::LocalServer { db, .. } = &target {
        let _guard = rt.enter();
        let _tracker = game_tracker::spawn_game_tracker(
            db.clone(),
            Duration::from_secs(60),
            tracker_flag.clone(),
        );
    }

    let base_url_for_setup = base_url.clone();
    let minimize_for_close = minimize_flag.clone();
    let bootstrap_for_tray = bootstrap_state.clone();
    let minimize_for_tray = minimize_flag.clone();

    tauri::Builder::default()
        .plugin(tauri_plugin_notification::init())
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_updater::Builder::new().build())
        .plugin(tauri_plugin_autostart::init(
            tauri_plugin_autostart::MacosLauncher::LaunchAgent,
            None,
        ))
        .setup(move |app| {
            // Navegar la ventana principal a la URL real (puerto efímero o remoto).
            if let Some(win) = app.get_webview_window("main") {
                if let Ok(parsed) = base_url_for_setup.parse() {
                    let _ = win.navigate(parsed);
                }
            }

            // Construir System Tray.
            let open_i = MenuItem::with_id(app, "open", "Abrir", true, None::<&str>)?;
            let search_i = MenuItem::with_id(
                app,
                "quick_search",
                "Buscar / Añadir (Ctrl+K)",
                true,
                None::<&str>,
            )?;
            let plus_i = MenuItem::with_id(
                app,
                "plus_one_episode",
                "+1 episodio rápido",
                true,
                None::<&str>,
            )?;
            let data_i = MenuItem::with_id(
                app,
                "change_data_dir",
                "Cambiar carpeta de datos",
                true,
                None::<&str>,
            )?;
            let autostart_enabled = app.autolaunch().is_enabled().unwrap_or(bootstrap.autostart);
            let autostart_i = CheckMenuItem::with_id(
                app,
                "toggle_autostart",
                "Arrancar con el sistema",
                true,
                autostart_enabled,
                None::<&str>,
            )?;
            let min_i = CheckMenuItem::with_id(
                app,
                "toggle_minimize_to_tray",
                "Minimizar a bandeja",
                true,
                minimize_for_tray.load(Ordering::Relaxed),
                None::<&str>,
            )?;
            let quit_i = MenuItem::with_id(app, "quit", "Salir", true, None::<&str>)?;
            let sep1 = PredefinedMenuItem::separator(app)?;
            let sep2 = PredefinedMenuItem::separator(app)?;

            let menu = Menu::with_items(
                app,
                &[
                    &open_i,
                    &search_i,
                    &plus_i,
                    &sep1,
                    &data_i,
                    &autostart_i,
                    &min_i,
                    &sep2,
                    &quit_i,
                ],
            )?;

            let base_url_for_menu = base_url_for_setup.clone();
            let bs_for_menu = bootstrap_for_tray.clone();
            let min_for_menu = minimize_for_tray.clone();

            let mut tray_builder = TrayIconBuilder::new()
                .menu(&menu)
                .tooltip(APP_NAME)
                .on_tray_icon_event(|tray, event| {
                    if let TrayIconEvent::Click {
                        button: MouseButton::Left,
                        button_state: MouseButtonState::Up,
                        ..
                    } = event
                    {
                        if let Some(win) = tray.app_handle().get_webview_window("main") {
                            let _ = win.show();
                            let _ = win.set_focus();
                        }
                    }
                })
                .on_menu_event(move |app, event| {
                    let Some(action) = tray::action_from_id(event.id.as_ref()) else {
                        return;
                    };
                    match action {
                        tray::TrayAction::Open
                        | tray::TrayAction::QuickSearch
                        | tray::TrayAction::PlusOneEpisode => {
                            if let Some(win) = app.get_webview_window("main") {
                                if let Some(route) = tray::route_for_action(action) {
                                    let full = format!("{base_url_for_menu}{route}");
                                    if let Ok(parsed) = full.parse() {
                                        let _ = win.navigate(parsed);
                                    }
                                }
                                let _ = win.show();
                                let _ = win.set_focus();
                            }
                        }
                        tray::TrayAction::ChangeDataDir => {
                            let bs_clone = bs_for_menu.clone();
                            let handle = app.clone();
                            app.dialog().file().pick_folder(move |folder| {
                                if let Some(path) = folder.and_then(|f| f.into_path().ok()) {
                                    if let Ok(mut bs) = bs_clone.write() {
                                        bs.backups_dir = path.join("backups");
                                        bs.data_dir = path;
                                        let _ = bs.save_to(BootstrapConfig::default_path());
                                    }
                                    let _ = handle
                                        .notification()
                                        .builder()
                                        .title(APP_NAME)
                                        .body("Carpeta de datos actualizada. Reinicia la app para aplicar el cambio.")
                                        .show();
                                }
                            });
                        }
                        tray::TrayAction::ToggleAutostart => {
                            let next = !app.autolaunch().is_enabled().unwrap_or(false);
                            if next {
                                let _ = app.autolaunch().enable();
                            } else {
                                let _ = app.autolaunch().disable();
                            }
                            if let Ok(mut bs) = bs_for_menu.write() {
                                bs.autostart = next;
                                let _ = bs.save_to(BootstrapConfig::default_path());
                            }
                        }
                        tray::TrayAction::ToggleMinimizeToTray => {
                            let next = !min_for_menu.load(Ordering::Relaxed);
                            min_for_menu.store(next, Ordering::Relaxed);
                            if let Ok(mut bs) = bs_for_menu.write() {
                                bs.minimize_to_tray = next;
                                let _ = bs.save_to(BootstrapConfig::default_path());
                            }
                        }
                        tray::TrayAction::Quit => {
                            app.exit(0);
                        }
                    }
                });

            if let Some(icon) = app.default_window_icon().cloned() {
                tray_builder = tray_builder.icon(icon);
            }
            tray_builder.build(app)?;

            // Comprobación silenciosa de actualizaciones en segundo plano.
            let app_handle = app.handle().clone();
            tauri::async_runtime::spawn(async move {
                if let Ok(info) = updater::check_for_updates(APP_VERSION).await {
                    if info.has_update {
                        let _ = app_handle
                            .notification()
                            .builder()
                            .title("Actualización disponible")
                            .body(format!(
                                "Media Catalog v{} está disponible (actual: v{}).",
                                info.latest_version, info.current_version
                            ))
                            .show();
                    }
                }
            });

            Ok(())
        })
        .on_window_event(move |window, event| {
            if let WindowEvent::CloseRequested { api, .. } = event {
                if minimize_for_close.load(Ordering::Relaxed) {
                    api.prevent_close();
                    let _ = window.hide();
                }
            }
        })
        .run(tauri::generate_context!())
        .expect("error while running tauri application");

    rt.block_on(target.shutdown());
}
