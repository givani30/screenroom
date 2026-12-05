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
}
