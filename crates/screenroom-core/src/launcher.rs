use std::collections::{HashMap, HashSet};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TvApp {
    pub id: String,
    pub label: String,
}

/// The actions the reference launcher offers for an installed app. A pinned app
/// can be moved or unpinned; an unpinned one can only be pinned.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AppAction {
    Move,
    TogglePin,
}

impl AppAction {
    pub fn label(self, pinned: bool) -> &'static str {
        match self {
            Self::Move => "Move favorite",
            Self::TogglePin if pinned => "Unpin from Home",
            Self::TogglePin => "Pin to Home",
        }
    }
}

pub fn app_actions(pinned: bool) -> &'static [AppAction] {
    const PINNED: &[AppAction] = &[AppAction::Move, AppAction::TogglePin];
    const UNPINNED: &[AppAction] = &[AppAction::TogglePin];
    if pinned { PINNED } else { UNPINNED }
}

/// A pending favorites order. The reference launcher keeps the order the user
/// is building separate from the saved one so that Back can cancel the edit and
/// only "Save order" writes it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FavoriteOrder {
    order: Vec<String>,
}

impl Launcher {
    pub fn favorite_order(&self) -> FavoriteOrder {
        FavoriteOrder {
            order: self.favorites.clone(),
        }
    }

    /// Moves `id` past the next installed favorite in `order`, matching the
    /// reference editor: favorites whose packages are missing from the current
    /// inventory are skipped, and their relative position is preserved.
    pub fn shift_favorite(&self, order: &mut FavoriteOrder, id: &str, forward: bool) -> bool {
        let available: Vec<&str> = order
            .order
            .iter()
            .filter(|candidate| self.app(candidate).is_some())
            .map(String::as_str)
            .collect();
        let Some(index) = available.iter().position(|candidate| *candidate == id) else {
            return false;
        };
        let neighbor = if forward {
            available.get(index + 1)
        } else {
            index.checked_sub(1).and_then(|index| available.get(index))
        };
        let Some(neighbor) = neighbor else {
            return false;
        };
        let old = order.order.iter().position(|candidate| candidate == id);
        let next = order
            .order
            .iter()
            .position(|candidate| candidate == neighbor);
        match (old, next) {
            (Some(old), Some(next)) => {
                order.order.swap(old, next);
                true
            }
            _ => false,
        }
    }
}

impl FavoriteOrder {
    pub fn ids(&self) -> &[String] {
        &self.order
    }

    /// The number of ids in the draft that are backed by an installed app.
    pub fn visible_len(&self, launcher: &Launcher) -> usize {
        self.order
            .iter()
            .filter(|candidate| launcher.app(candidate).is_some())
            .count()
    }

    /// One-based position among the favorites that are currently installed.
    pub fn visible_position(&self, launcher: &Launcher, id: &str) -> Option<usize> {
        self.order
            .iter()
            .filter(|candidate| launcher.app(candidate).is_some())
            .position(|candidate| candidate == id)
            .map(|index| index + 1)
    }
}

#[derive(Default)]
pub struct Launcher {
    apps: Vec<TvApp>,
    app_indices: HashMap<String, usize>,
    search_labels: Vec<String>,
    pinned: HashSet<String>,
    favorites: Vec<String>,
}

impl Launcher {
    pub fn replace_apps(&mut self, apps: Vec<TvApp>) {
        self.app_indices.clear();
        self.search_labels.clear();
        for (index, app) in apps.iter().enumerate() {
            self.app_indices.entry(app.id.clone()).or_insert(index);
            self.search_labels.push(app.label.to_lowercase());
        }
        self.apps = apps;
    }

    pub fn restore_favorites(&mut self, favorites: Vec<String>) {
        self.favorites.clear();
        self.pinned.clear();
        for app in favorites {
            if self.pinned.insert(app.clone()) {
                self.favorites.push(app);
            }
        }
    }

    pub fn set_pinned(&mut self, id: &str, pinned: bool) {
        if pinned {
            if self.pinned.insert(id.to_owned()) {
                self.favorites.push(id.to_owned());
            }
        } else if self.pinned.remove(id) {
            self.favorites.retain(|app| app != id);
        }
    }

    pub fn is_pinned(&self, id: &str) -> bool {
        self.pinned.contains(id)
    }

    pub fn favorite_ids(&self) -> &[String] {
        &self.favorites
    }

    pub fn visible_favorites(&self) -> impl Iterator<Item = &TvApp> {
        self.favorites.iter().filter_map(|id| self.app(id))
    }

    pub fn apps(&self) -> &[TvApp] {
        &self.apps
    }

    pub fn app(&self, id: &str) -> Option<&TvApp> {
        self.apps.get(*self.app_indices.get(id)?)
    }

    pub fn matching_apps(&self, query: &str) -> impl Iterator<Item = &TvApp> {
        let query = query.trim().to_lowercase();
        self.apps
            .iter()
            .zip(&self.search_labels)
            .filter_map(move |(app, label)| label.contains(&query).then_some(app))
    }

    /// Guards activation so a stale selection can never launch an app that the
    /// current query filters out.
    pub fn matches(&self, query: &str, id: &str) -> bool {
        self.matching_apps(query).any(|app| app.id == id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn favorite_order_survives_temporarily_missing_apps_and_refresh() {
        let app = |id: &str| TvApp {
            id: id.into(),
            label: format!("App {id}"),
        };
        let mut launcher = Launcher::default();
        launcher.restore_favorites(vec!["b".into(), "a".into(), "b".into()]);
        launcher.replace_apps(vec![app("a")]);
        assert_eq!(
            launcher
                .visible_favorites()
                .map(|app| app.id.as_str())
                .collect::<Vec<_>>(),
            ["a"]
        );
        launcher.replace_apps(vec![app("a"), app("b"), app("c")]);
        assert_eq!(
            launcher
                .visible_favorites()
                .map(|app| app.id.as_str())
                .collect::<Vec<_>>(),
            ["b", "a"]
        );
        let mut order = launcher.favorite_order();
        assert!(launcher.shift_favorite(&mut order, "a", false));
        launcher.restore_favorites(order.ids().to_vec());
        launcher.set_pinned("b", false);
        launcher.set_pinned("c", true);
        assert_eq!(launcher.favorite_ids(), ["a", "c"]);
        assert_eq!(
            launcher
                .matching_apps(" APP B ")
                .map(|app| app.id.as_str())
                .collect::<Vec<_>>(),
            ["b"]
        );
    }

    #[test]
    fn pinned_apps_offer_move_and_unpin_first() {
        assert_eq!(
            app_actions(true),
            [AppAction::Move, AppAction::TogglePin].as_slice()
        );
        assert_eq!(app_actions(false), [AppAction::TogglePin].as_slice());
        assert_eq!(AppAction::Move.label(true), "Move favorite");
        assert_eq!(AppAction::TogglePin.label(true), "Unpin from Home");
        assert_eq!(AppAction::TogglePin.label(false), "Pin to Home");
    }

    #[test]
    fn favorites_editor_skips_missing_packages_and_only_saves_on_request() {
        let app = |id: &str| TvApp {
            id: id.into(),
            label: format!("App {id}"),
        };
        let mut launcher = Launcher::default();
        launcher.replace_apps(vec![app("a"), app("b"), app("c")]);
        launcher.restore_favorites(vec!["a".into(), "gone".into(), "b".into(), "c".into()]);

        // "b" and "c" are adjacent once the missing package is skipped.
        let mut order = launcher.favorite_order();
        assert!(launcher.shift_favorite(&mut order, "c", false));
        assert_eq!(
            order.ids(),
            [
                "a".to_owned(),
                "gone".to_owned(),
                "c".to_owned(),
                "b".to_owned()
            ]
        );
        assert_eq!(launcher.favorite_ids(), ["a", "gone", "b", "c"]);
        assert_eq!(order.visible_position(&launcher, "c"), Some(2));
        assert_eq!(order.visible_len(&launcher), 3);

        // The draft is discarded unless it is saved explicitly.
        let mut cancelled = launcher.favorite_order();
        assert!(launcher.shift_favorite(&mut cancelled, "a", true));
        assert_eq!(launcher.favorite_ids(), ["a", "gone", "b", "c"]);

        launcher.restore_favorites(order.ids().to_vec());
        assert_eq!(launcher.favorite_ids(), ["a", "gone", "c", "b"]);
    }

    #[test]
    fn favorites_editor_stops_at_the_visible_ends() {
        let app = |id: &str| TvApp {
            id: id.into(),
            label: format!("App {id}"),
        };
        let mut launcher = Launcher::default();
        launcher.replace_apps(vec![app("a"), app("b")]);
        launcher.restore_favorites(vec!["a".into(), "b".into(), "gone".into()]);
        let mut order = launcher.favorite_order();
        assert!(!launcher.shift_favorite(&mut order, "a", false));
        assert!(!launcher.shift_favorite(&mut order, "b", true));
        assert!(!launcher.shift_favorite(&mut order, "gone", true));
        assert_eq!(order.ids(), ["a", "b", "gone"]);
    }

    #[test]
    fn search_submission_never_falls_back_to_a_filtered_out_selection() {
        let mut launcher = Launcher::default();
        launcher.replace_apps(
            [
                ("prime", "Prime Video"),
                ("screenroom", "Screenroom"),
                ("settings", "Settings"),
            ]
            .map(|(id, label)| TvApp {
                id: id.into(),
                label: label.into(),
            })
            .to_vec(),
        );

        // The drawer may still hold Prime Video as its selection when the
        // search is submitted; the query must win.
        assert_eq!(
            launcher
                .matching_apps("screenroom")
                .next()
                .map(|app| app.id.as_str()),
            Some("screenroom")
        );
        assert!(!launcher.matches("screenroom", "prime"));
        assert!(launcher.matches("screenroom", "screenroom"));
        assert_eq!(launcher.matching_apps("no such app").next(), None);
        assert!(!launcher.matches("no such app", "prime"));

        // An empty query keeps the previous behaviour: every app is a
        // candidate and nothing is blocked.
        assert_eq!(
            launcher
                .matching_apps("  ")
                .next()
                .map(|app| app.id.as_str()),
            Some("prime")
        );
        assert!(launcher.matches("", "settings"));
    }
}
