use std::collections::BTreeMap;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Shelf {
    pub id: String,
    pub items: Vec<String>,
    pub visible: bool,
    pub show_empty_target: bool,
}

impl Shelf {
    fn focusable(&self) -> bool {
        self.visible && (!self.items.is_empty() || self.show_empty_target)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Focus {
    Toolbar,
    ToolbarSettings,
    Shelf { row: String, item: Option<String> },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Direction {
    Up,
    Down,
    Left,
    Right,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Route {
    #[default]
    Home,
    AppDrawer,
    AppActions(String),
    EditFavorites,
    Settings,
    HomeRows,
    Sources,
    TmdbToken,
    HomeButton,
    Credits,
    Jellyfin,
    Details(String),
    ContextActions(Focus),
}

#[derive(Debug)]
struct Modal {
    route: Route,
    origin: Focus,
}

#[derive(Debug)]
pub struct HomeNavigation {
    shelves: Vec<Shelf>,
    focus: Focus,
    remembered: BTreeMap<String, String>,
    modals: Vec<Modal>,
    last_toolbar: Focus,
}

impl HomeNavigation {
    pub fn new(shelves: Vec<Shelf>) -> Self {
        let mut navigation = Self {
            shelves,
            focus: Focus::Toolbar,
            remembered: BTreeMap::new(),
            modals: Vec::new(),
            last_toolbar: Focus::Toolbar,
        };
        navigation.home();
        navigation
    }

    pub fn focus(&self) -> &Focus {
        &self.focus
    }

    pub fn route(&self) -> &Route {
        self.modals
            .last()
            .map_or(&Route::Home, |modal| &modal.route)
    }

    pub fn open(&mut self, route: Route) {
        if route == Route::Home {
            self.home();
        } else {
            self.modals.push(Modal {
                route,
                origin: self.focus.clone(),
            });
        }
    }

    pub fn back(&mut self) -> bool {
        let Some(modal) = self.modals.pop() else {
            if matches!(&self.focus, Focus::Shelf { row, .. } if row != "favorites") {
                self.home();
                return true;
            }
            return false;
        };
        self.restore(&modal.origin);
        true
    }

    pub fn home(&mut self) {
        self.modals.clear();
        self.focus = self
            .shelves
            .iter()
            .find(|row| row.id == "favorites" && row.focusable())
            .or_else(|| self.shelves.iter().find(|row| row.focusable()))
            .map_or(Focus::Toolbar, |row| self.target(row));
    }

    pub fn replace_shelves(&mut self, shelves: Vec<Shelf>) {
        let old_index = match &self.focus {
            Focus::Shelf {
                row,
                item: Some(item),
            } => self
                .shelves
                .iter()
                .find(|shelf| shelf.id == *row)
                .and_then(|shelf| shelf.items.iter().position(|candidate| candidate == item)),
            _ => None,
        };
        self.shelves = shelves;
        if let (
            Some(index),
            Focus::Shelf {
                row,
                item: Some(item),
            },
        ) = (old_index, &self.focus)
            && let Some(shelf) = self
                .shelves
                .iter()
                .find(|shelf| shelf.id == *row && shelf.focusable())
            && !shelf.items.contains(item)
            && !shelf.items.is_empty()
        {
            self.focus = Focus::Shelf {
                row: row.clone(),
                item: Some(shelf.items[index.min(shelf.items.len() - 1)].clone()),
            };
            self.remember_focus();
            return;
        }
        self.focus = self.resolve(&self.focus);
        self.remember_focus();
    }

    pub fn restore(&mut self, origin: &Focus) {
        self.focus = self.resolve(origin);
        self.remember_focus();
    }

    pub fn move_focus(&mut self, direction: Direction) {
        self.remember_focus();
        let next = match &self.focus {
            Focus::Toolbar | Focus::ToolbarSettings if direction == Direction::Down => self
                .shelves
                .iter()
                .find(|row| row.focusable())
                .map(|row| self.target(row)),
            Focus::Toolbar if direction == Direction::Right => Some(Focus::ToolbarSettings),
            Focus::ToolbarSettings if direction == Direction::Left => Some(Focus::Toolbar),
            Focus::Toolbar | Focus::ToolbarSettings => None,
            Focus::Shelf { row, item } => {
                let Some(index) = self.shelves.iter().position(|shelf| shelf.id == *row) else {
                    return;
                };
                match direction {
                    Direction::Up => Some(
                        self.shelves[..index]
                            .iter()
                            .rev()
                            .find(|row| row.focusable())
                            .map_or_else(|| self.last_toolbar.clone(), |row| self.target(row)),
                    ),
                    Direction::Down => self.shelves[index + 1..]
                        .iter()
                        .find(|row| row.focusable())
                        .map(|row| self.target(row)),
                    Direction::Left | Direction::Right => {
                        let items = &self.shelves[index].items;
                        item.as_ref()
                            .and_then(|item| items.iter().position(|id| id == item))
                            .and_then(|position| match direction {
                                Direction::Left => position.checked_sub(1),
                                _ => position.checked_add(1),
                            })
                            .and_then(|position| items.get(position))
                            .map(|item| Focus::Shelf {
                                row: row.clone(),
                                item: Some(item.clone()),
                            })
                    }
                }
            }
        };
        if let Some(next) = next {
            self.focus = next;
            if matches!(self.focus, Focus::Toolbar | Focus::ToolbarSettings) {
                self.last_toolbar = self.focus.clone();
            }
            self.remember_focus();
        }
    }

    fn remember_focus(&mut self) {
        if let Focus::Shelf {
            row,
            item: Some(item),
        } = &self.focus
        {
            self.remembered.insert(row.clone(), item.clone());
        }
    }

    fn resolve(&self, origin: &Focus) -> Focus {
        let Focus::Shelf { row, item } = origin else {
            return origin.clone();
        };
        if let Some(shelf) = self
            .shelves
            .iter()
            .find(|shelf| shelf.id == *row && shelf.focusable())
        {
            if item.as_ref().is_some_and(|id| shelf.items.contains(id)) {
                return origin.clone();
            }
            return self.target(shelf);
        }
        self.shelves
            .iter()
            .find(|shelf| shelf.focusable())
            .map_or(Focus::Toolbar, |shelf| self.target(shelf))
    }

    fn target(&self, shelf: &Shelf) -> Focus {
        let item = self
            .remembered
            .get(&shelf.id)
            .filter(|id| shelf.items.contains(id))
            .or_else(|| shelf.items.first())
            .cloned();
        Focus::Shelf {
            row: shelf.id.clone(),
            item,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn shelf(id: &str, items: &[&str]) -> Shelf {
        Shelf {
            id: id.into(),
            items: items.iter().map(|item| (*item).into()).collect(),
            visible: true,
            show_empty_target: id == "favorites",
        }
    }

    fn target(row: &str, item: Option<&str>) -> Focus {
        Focus::Shelf {
            row: row.into(),
            item: item.map(str::to_owned),
        }
    }

    #[test]
    fn favorites_starts_focused_and_toolbar_down_uses_visible_order() {
        let mut hidden = shelf("hidden", &["ignored"]);
        hidden.visible = false;
        let mut home = HomeNavigation::new(vec![
            hidden,
            shelf("empty", &[]),
            shelf("apps", &["settings"]),
            shelf("favorites", &[]),
        ]);
        assert_eq!(home.focus(), &target("favorites", None));
        home.move_focus(Direction::Up);
        home.move_focus(Direction::Up);
        assert_eq!(home.focus(), &Focus::Toolbar);
        home.move_focus(Direction::Down);
        assert_eq!(home.focus(), &target("apps", Some("settings")));
    }

    #[test]
    fn settings_toolbar_restores_focus_and_back_leaves_discovery() {
        let mut home =
            HomeNavigation::new(vec![shelf("favorites", &["a"]), shelf("media", &["b"])]);
        home.move_focus(Direction::Up);
        home.move_focus(Direction::Right);
        home.open(Route::Settings);
        assert!(home.back());
        assert_eq!(home.focus(), &Focus::ToolbarSettings);
        home.move_focus(Direction::Down);
        home.move_focus(Direction::Up);
        assert_eq!(home.focus(), &Focus::ToolbarSettings);
        home.move_focus(Direction::Down);
        home.move_focus(Direction::Down);
        assert!(home.back());
        assert_eq!(home.focus(), &target("favorites", Some("a")));
    }

    #[test]
    fn repeats_clamp_and_refresh_preserves_row_memory_and_stable_ids() {
        let mut home = HomeNavigation::new(vec![
            shelf("favorites", &["a", "b"]),
            shelf("media", &["c"]),
        ]);
        for _ in 0..50 {
            home.move_focus(Direction::Right);
        }
        let origin = target("favorites", Some("b"));
        assert_eq!(home.focus(), &origin);
        home.move_focus(Direction::Down);
        home.move_focus(Direction::Up);
        assert_eq!(home.focus(), &origin);
        home.replace_shelves(vec![
            shelf("media", &["c"]),
            shelf("favorites", &["b", "a"]),
        ]);
        assert_eq!(home.focus(), &origin);
        home.replace_shelves(vec![shelf("media", &["c"]), shelf("favorites", &["a"])]);
        home.restore(&origin);
        assert_eq!(home.focus(), &target("favorites", Some("a")));
        home.replace_shelves(vec![]);
        home.restore(&origin);
        assert_eq!(home.focus(), &Focus::Toolbar);
    }

    #[test]
    fn modal_back_restores_origin_after_refresh_and_home_clears_nested_routes() {
        let mut home = HomeNavigation::new(vec![
            shelf("favorites", &["a"]),
            shelf("media", &["b", "c", "d"]),
        ]);
        home.move_focus(Direction::Down);
        home.move_focus(Direction::Right);
        home.open(Route::Details("c".into()));
        home.replace_shelves(vec![
            shelf("favorites", &["a"]),
            shelf("media", &["b", "d"]),
        ]);
        assert_eq!(home.route(), &Route::Details("c".into()));
        assert_eq!(home.focus(), &target("media", Some("d")));
        assert!(home.back());
        assert_eq!(home.focus(), &target("media", Some("d")));
        home.open(Route::AppDrawer);
        home.open(Route::Settings);
        home.home();
        assert_eq!(home.focus(), &target("favorites", Some("a")));
        assert!(!home.back());
    }
}
