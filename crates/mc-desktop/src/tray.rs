#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TrayAction {
    Open,
    QuickSearch,
    PlusOneEpisode,
    ChangeDataDir,
    ToggleAutostart,
    ToggleMinimizeToTray,
    Quit,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TrayMenuItem {
    pub id: &'static str,
    pub label: &'static str,
    pub action: TrayAction,
    pub checkable: bool,
}

pub fn default_menu_items() -> Vec<TrayMenuItem> {
    vec![
        TrayMenuItem {
            id: "open",
            label: "Abrir",
            action: TrayAction::Open,
            checkable: false,
        },
        TrayMenuItem {
            id: "quick_search",
            label: "Buscar / Añadir (Ctrl+K)",
            action: TrayAction::QuickSearch,
            checkable: false,
        },
        TrayMenuItem {
            id: "plus_one_episode",
            label: "+1 episodio rápido",
            action: TrayAction::PlusOneEpisode,
            checkable: false,
        },
        TrayMenuItem {
            id: "change_data_dir",
            label: "Cambiar carpeta de datos",
            action: TrayAction::ChangeDataDir,
            checkable: false,
        },
        TrayMenuItem {
            id: "toggle_autostart",
            label: "Arrancar con el sistema",
            action: TrayAction::ToggleAutostart,
            checkable: true,
        },
        TrayMenuItem {
            id: "toggle_minimize_to_tray",
            label: "Minimizar a bandeja",
            action: TrayAction::ToggleMinimizeToTray,
            checkable: true,
        },
        TrayMenuItem {
            id: "quit",
            label: "Salir",
            action: TrayAction::Quit,
            checkable: false,
        },
    ]
}

pub fn action_from_id(id: &str) -> Option<TrayAction> {
    default_menu_items()
        .into_iter()
        .find(|m| m.id == id)
        .map(|m| m.action)
}

pub fn route_for_action(action: TrayAction) -> Option<&'static str> {
    match action {
        TrayAction::Open => Some("/"),
        TrayAction::QuickSearch => Some("/?cmdk=1"),
        TrayAction::PlusOneEpisode => Some("/#siguiendo"),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tray_menu_contains_expected_actions() {
        let items = default_menu_items();
        assert_eq!(items.len(), 7);
        for item in &items {
            assert_eq!(action_from_id(item.id), Some(item.action));
        }
        assert_eq!(route_for_action(TrayAction::Open), Some("/"));
        assert_eq!(route_for_action(TrayAction::QuickSearch), Some("/?cmdk=1"));
        assert_eq!(action_from_id("unknown"), None);
    }
}
