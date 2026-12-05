#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TvApp {
    pub id: String,
    pub label: String,
}

#[derive(Default)]
pub struct Launcher {
    apps: Vec<TvApp>,
    favorites: Vec<String>,
}

impl Launcher {
    pub fn replace_apps(&mut self, apps: Vec<TvApp>) {
        self.apps = apps;
    }

    pub fn restore_favorites(&mut self, favorites: Vec<String>) {
        self.favorites.clear();
        for app in favorites {
            if !self.favorites.contains(&app) {
                self.favorites.push(app);
            }
        }
    }

    pub fn set_pinned(&mut self, id: &str, pinned: bool) {
        if pinned {
            if !self.is_pinned(id) {
                self.favorites.push(id.to_owned());
            }
        } else {
            self.favorites.retain(|app| app != id);
        }
    }

    pub fn move_pin(&mut self, id: &str, delta: isize) {
        if let Some(position) = self.favorites.iter().position(|app| app == id)
            && let Some(next) = position.checked_add_signed(delta)
            && next < self.favorites.len()
        {
            self.favorites.swap(position, next);
        }
    }

    pub fn is_pinned(&self, id: &str) -> bool {
        self.favorites.iter().any(|app| app == id)
    }

    pub fn favorite_ids(&self) -> &[String] {
        &self.favorites
    }

    pub fn visible_favorites(&self) -> impl Iterator<Item = &TvApp> {
        self.favorites.iter().filter_map(|id| self.app(id))
    }

    pub fn app(&self, id: &str) -> Option<&TvApp> {
        self.apps.iter().find(|app| app.id == id)
    }

    pub fn matching_apps(&self, query: &str) -> impl Iterator<Item = &TvApp> {
        let query = query.trim().to_lowercase();
        self.apps
            .iter()
            .filter(move |app| app.label.to_lowercase().contains(&query))
    }

    /// Resolves what a submitted drawer search would launch.
    pub fn first_match(&self, query: &str) -> Option<&TvApp> {
        self.matching_apps(query).next()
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
        launcher.move_pin("a", -1);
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
                .first_match("screenroom")
                .map(|app| app.id.as_str()),
            Some("screenroom")
        );
        assert!(!launcher.matches("screenroom", "prime"));
        assert!(launcher.matches("screenroom", "screenroom"));
        assert_eq!(launcher.first_match("no such app"), None);
        assert!(!launcher.matches("no such app", "prime"));

        // An empty query keeps the previous behaviour: every app is a
        // candidate and nothing is blocked.
        assert_eq!(
            launcher.first_match("  ").map(|app| app.id.as_str()),
            Some("prime")
        );
        assert!(launcher.matches("", "settings"));
    }
}
