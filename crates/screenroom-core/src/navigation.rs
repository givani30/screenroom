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
    ToolbarSearch,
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
    Onboarding,
    Search,
    AppDrawer,
    AppActions(String),
    Settings,
    Details(String),
    ContextActions(Focus),
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LongPressTracker<T> {
    active: Option<T>,
    suppress_until_up: bool,
}

impl<T> LongPressTracker<T> {
    #[must_use]
    pub fn new() -> Self {
        Self {
            active: None,
            suppress_until_up: false,
        }
    }

    #[must_use]
    pub fn is_suppressed(&self) -> bool {
        self.suppress_until_up
    }

    #[must_use]
    pub fn is_active(&self) -> bool {
        self.active.is_some()
    }

    /// Starts tracking a key-down press when not already active or suppressed.
    pub fn begin(&mut self, target: T) -> bool {
        if self.suppress_until_up || self.active.is_some() {
            return false;
        }
        self.active = Some(target);
        true
    }

    /// Records a press target if none is active yet (used by non-timer key-down
    /// and synthetic click activation).
    pub fn ensure(&mut self, target: T) {
        self.active.get_or_insert(target);
    }

    /// Fires a long-press if `expected` matches the active press, suppressing
    /// repeats and the matching key-up until release.
    pub fn fire_long_press(&mut self, expected: &T) -> bool
    where
        T: PartialEq,
    {
        if self.active.as_ref() == Some(expected) {
            self.active = None;
            self.suppress_until_up = true;
            true
        } else {
            false
        }
    }

    /// Completes a key-up; returns `None` if the press was cancelled or already
    /// consumed by a long-press.
    pub fn release(&mut self) -> Option<T> {
        if self.suppress_until_up {
            self.suppress_until_up = false;
            self.active = None;
            return None;
        }
        self.active.take()
    }

    /// Cancels any pending short-press without clearing `suppress_until_up`.
    pub fn cancel(&mut self) {
        self.active = None;
    }

    /// Clears both active press and suppression (e.g. window blur or Home key).
    pub fn reset(&mut self) {
        self.active = None;
        self.suppress_until_up = false;
    }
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
    preferred_initial_row: Option<String>,
}

impl HomeNavigation {
    pub fn new(shelves: Vec<Shelf>) -> Self {
        Self::with_preferred_row(shelves, Some("favorites".into()))
    }

    pub fn with_preferred_row(shelves: Vec<Shelf>, preferred_initial_row: Option<String>) -> Self {
        let mut navigation = Self {
            shelves,
            focus: Focus::Toolbar,
            remembered: BTreeMap::new(),
            modals: Vec::new(),
            last_toolbar: Focus::Toolbar,
            preferred_initial_row,
        };
        navigation.home();
        navigation
    }

    pub fn set_preferred_initial_row(&mut self, row_id: Option<String>) {
        self.preferred_initial_row = row_id;
    }

    fn initial_target_row(&self) -> Option<&Shelf> {
        self.preferred_initial_row
            .as_deref()
            .and_then(|preferred| {
                self.shelves
                    .iter()
                    .find(|row| row.id == preferred && row.focusable())
            })
            .or_else(|| self.shelves.iter().find(|row| row.focusable()))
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
            let initial_id = self.initial_target_row().map(|row| row.id.as_str());
            if matches!(&self.focus, Focus::Shelf { row, .. } if Some(row.as_str()) != initial_id) {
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
            .initial_target_row()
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
            Focus::ToolbarSearch | Focus::Toolbar | Focus::ToolbarSettings
                if direction == Direction::Down =>
            {
                self.shelves
                    .iter()
                    .find(|row| row.focusable())
                    .map(|row| self.target(row))
            }
            Focus::ToolbarSearch if direction == Direction::Right => Some(Focus::Toolbar),
            Focus::Toolbar if direction == Direction::Left => Some(Focus::ToolbarSearch),
            Focus::Toolbar if direction == Direction::Right => Some(Focus::ToolbarSettings),
            Focus::ToolbarSettings if direction == Direction::Left => Some(Focus::Toolbar),
            Focus::ToolbarSearch | Focus::Toolbar | Focus::ToolbarSettings => None,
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
            if matches!(
                self.focus,
                Focus::ToolbarSearch | Focus::Toolbar | Focus::ToolbarSettings
            ) {
                self.last_toolbar = self.focus.clone();
            }
            self.remember_focus();
        }
    }

    pub fn move_focus_vertical_spatial<F>(&mut self, direction: Direction, item_center_x: F)
    where
        F: Fn(&str, usize) -> f32,
    {
        if !matches!(direction, Direction::Up | Direction::Down) {
            self.move_focus(direction);
            return;
        }
        let Focus::Shelf { row, item } = &self.focus else {
            self.move_focus(direction);
            return;
        };
        let Some(index) = self.shelves.iter().position(|shelf| shelf.id == *row) else {
            return;
        };
        let dest = match direction {
            Direction::Up => self.shelves[..index]
                .iter()
                .rev()
                .find(|shelf| shelf.focusable()),
            Direction::Down => self.shelves[index + 1..]
                .iter()
                .find(|shelf| shelf.focusable()),
            _ => unreachable!(),
        };
        let next = match dest {
            None if direction == Direction::Up => Some(self.last_toolbar.clone()),
            None => None,
            Some(dest) if dest.items.is_empty() => Some(Focus::Shelf {
                row: dest.id.clone(),
                item: None,
            }),
            Some(dest) => {
                let best_item = item
                    .as_ref()
                    .and_then(|id| {
                        self.shelves[index]
                            .items
                            .iter()
                            .position(|candidate| candidate == id)
                    })
                    .map(|cur_idx| {
                        let target_x = item_center_x(row, cur_idx);
                        (0..dest.items.len())
                            .min_by(|&a, &b| {
                                let da = (item_center_x(&dest.id, a) - target_x).abs();
                                let db = (item_center_x(&dest.id, b) - target_x).abs();
                                da.total_cmp(&db).then_with(|| a.cmp(&b))
                            })
                            .unwrap_or(0)
                    })
                    .and_then(|best_idx| dest.items.get(best_idx))
                    .or_else(|| dest.items.first())
                    .cloned();
                Some(Focus::Shelf {
                    row: dest.id.clone(),
                    item: best_item,
                })
            }
        };
        if let Some(next) = next {
            self.focus = next;
            if matches!(
                self.focus,
                Focus::ToolbarSearch | Focus::Toolbar | Focus::ToolbarSettings
            ) {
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
    fn search_route_back_restores_the_home_focus_origin() {
        let mut home = HomeNavigation::new(vec![shelf("favorites", &["a"])]);
        let origin = home.focus().clone();
        home.open(Route::Search);
        assert_eq!(home.route(), &Route::Search);
        assert!(home.back());
        assert_eq!(home.focus(), &origin);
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

    struct Lcg(u64);

    impl Lcg {
        fn next(&mut self) -> u64 {
            self.0 = self
                .0
                .wrapping_mul(6_364_136_223_846_793_005)
                .wrapping_add(1_442_695_040_888_963_407);
            self.0 >> 33
        }

        fn below(&mut self, limit: usize) -> usize {
            if limit == 0 {
                0
            } else {
                (self.next() % limit as u64) as usize
            }
        }

        fn chance(&mut self) -> bool {
            self.next() & 1 == 0
        }
    }

    fn assert_valid(navigation: &HomeNavigation) {
        match navigation.focus() {
            Focus::ToolbarSearch | Focus::Toolbar | Focus::ToolbarSettings => {}
            Focus::Shelf { row, item } => {
                let shelf = navigation
                    .shelves
                    .iter()
                    .find(|shelf| shelf.id == *row)
                    .unwrap_or_else(|| panic!("focus points at missing row {row}"));
                assert!(shelf.visible, "focus points at hidden row {row}");
                if shelf.items.is_empty() {
                    assert!(shelf.show_empty_target, "focus points at empty row {row}");
                    assert!(item.is_none(), "empty row {row} focused an item");
                } else {
                    let item = item
                        .as_ref()
                        .unwrap_or_else(|| panic!("row {row} has items but no focused item"));
                    assert!(
                        shelf.items.contains(item),
                        "row {row} focused missing item {item}"
                    );
                }
            }
        }
    }

    fn random_shelves(random: &mut Lcg) -> Vec<Shelf> {
        let count = random.below(6);
        let mut shelves = Vec::new();
        for index in 0..count {
            let id = if index == 0 && random.chance() {
                "favorites".to_owned()
            } else {
                format!("row-{index}-{}", random.below(4))
            };
            if shelves.iter().any(|shelf: &Shelf| shelf.id == id) {
                continue;
            }
            let items = (0..random.below(6))
                .map(|item| format!("{id}-item-{item}"))
                .collect::<Vec<_>>();
            shelves.push(Shelf {
                id,
                items,
                visible: random.chance(),
                show_empty_target: index == 0 && random.chance(),
            });
        }
        shelves
    }

    #[test]
    fn random_navigation_sequences_always_leave_a_valid_focus_target() {
        let mut random = Lcg(0x5eed_5c72_6e6d);
        for _ in 0..200 {
            let shelves = random_shelves(&mut random);
            let mut navigation = HomeNavigation::new(shelves.clone());
            assert_valid(&navigation);
            for _ in 0..80 {
                match random.below(9) {
                    0 => navigation.move_focus(Direction::Up),
                    1 => navigation.move_focus(Direction::Down),
                    2 => navigation.move_focus(Direction::Left),
                    3 => navigation.move_focus(Direction::Right),
                    4 => navigation.open(Route::Settings),
                    5 => navigation.open(Route::Details("random".into())),
                    6 => {
                        navigation.back();
                    }
                    7 => navigation.home(),
                    _ => {
                        let next = random_shelves(&mut random);
                        navigation.replace_shelves(next);
                    }
                }
                assert_valid(&navigation);
            }
        }
    }

    #[test]
    fn refresh_keeps_focus_when_the_same_item_is_still_present() {
        let mut random = Lcg(0xfeed_1234);
        for _ in 0..400 {
            let mut shelves = random_shelves(&mut random);
            let mut navigation = HomeNavigation::new(shelves.clone());
            for _ in 0..10 {
                navigation.move_focus(Direction::Down);
                navigation.move_focus(Direction::Right);
            }
            let origin = navigation.focus().clone();
            if let Focus::Shelf {
                row,
                item: Some(item),
            } = &origin
            {
                let mut reordered = shelves.clone();
                reordered.reverse();
                if let Some(shelf) = reordered.iter_mut().find(|shelf| shelf.id == *row) {
                    shelf.visible = true;
                    shelf.items.retain(|candidate| candidate != item);
                    shelf.items.push(item.clone());
                }
                shelves = reordered;
                navigation.replace_shelves(shelves.clone());
                assert_eq!(navigation.focus(), &origin);
                assert_valid(&navigation);
            }
        }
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

    #[test]
    fn spatial_vertical_navigation_picks_visually_aligned_item() {
        let mut home = HomeNavigation::new(vec![
            shelf("favorites", &["f0", "f1", "f2", "f3", "f4", "f5"]),
            shelf("row_a", &["a0", "a1", "a2", "a3", "a4", "a5"]),
            shelf("row_b", &["b0", "b1", "b2", "b3"]),
        ]);
        // Remember b0 in row_b, then move back up to row_a and scroll/move right to a2.
        home.move_focus(Direction::Down); // row_a: a0
        home.move_focus(Direction::Down); // row_b: b0
        home.move_focus(Direction::Up); // row_a: a0
        home.move_focus(Direction::Right); // a1
        home.move_focus(Direction::Right); // a2

        // Same-width unscrolled: Down from a2 picks b2 instead of remembered b0.
        home.move_focus_vertical_spatial(Direction::Down, |_, idx| idx as f32 * 13.25 + 6.1875);
        assert_eq!(home.focus(), &target("row_b", Some("b2")));

        // Shorter destination row clamps to its rightmost item (b3 -> row_b has 4 items).
        home.move_focus_vertical_spatial(Direction::Up, |_, idx| idx as f32 * 13.25 + 6.1875);
        home.move_focus(Direction::Right); // a3
        home.move_focus(Direction::Right); // a4
        home.move_focus(Direction::Right); // a5
        home.move_focus_vertical_spatial(Direction::Down, |_, idx| idx as f32 * 13.25 + 6.1875);
        assert_eq!(home.focus(), &target("row_b", Some("b3")));

        // After scrolling row_a left by four slots, a5 aligns with b1.
        home.restore(&target("row_a", Some("a5")));
        home.move_focus_vertical_spatial(Direction::Down, |row, idx| {
            let offset = if row == "row_a" { -4.0 * 13.25 } else { 0.0 };
            idx as f32 * 13.25 + 6.1875 + offset
        });
        assert_eq!(home.focus(), &target("row_b", Some("b1")));

        // Mixed card widths: favorites (7.875 + 0.875 = 8.75) vs row_a (12.375 + 0.875 = 13.25).
        // f2 center = 2*8.75 + 3.9375 = 21.4375. row_a: a0=6.1875, a1=19.4375, a2=32.6875 -> picks a1!
        home.home();
        home.move_focus(Direction::Right); // f1
        home.move_focus(Direction::Right); // f2
        home.move_focus_vertical_spatial(Direction::Down, |row, idx| {
            let w = if row == "favorites" { 7.875 } else { 12.375 };
            idx as f32 * (w + 0.875) + w * 0.5
        });
        assert_eq!(home.focus(), &target("row_a", Some("a1")));
    }

    #[test]
    fn preferred_initial_row_starts_focused_and_toolbar_down_hits_first_visible() {
        let mut home = HomeNavigation::with_preferred_row(
            vec![
                shelf("watch-next", &["wn1"]),
                shelf("favorites", &["fav1"]),
                shelf("trending-movies", &["m1"]),
            ],
            Some("trending-movies".into()),
        );
        assert_eq!(home.focus(), &target("trending-movies", Some("m1")));
        home.move_focus(Direction::Up); // favorites
        home.move_focus(Direction::Up); // watch-next
        home.move_focus(Direction::Up); // Toolbar
        assert_eq!(home.focus(), &Focus::Toolbar);
        home.move_focus(Direction::Down);
        assert_eq!(home.focus(), &target("watch-next", Some("wn1")));

        // Fallback when preferred row is empty/hidden.
        home.replace_shelves(vec![
            shelf("watch-next", &["wn1"]),
            shelf("favorites", &["fav1"]),
            shelf("trending-movies", &[]),
        ]);
        home.home();
        assert_eq!(home.focus(), &target("watch-next", Some("wn1")));
    }

    #[test]
    fn toolbar_search_navigates_and_remembers_last_toolbar_pill() {
        let mut home = HomeNavigation::new(vec![shelf("favorites", &["a"])]);
        home.move_focus(Direction::Up);
        assert_eq!(home.focus(), &Focus::Toolbar);

        home.move_focus(Direction::Left);
        assert_eq!(home.focus(), &Focus::ToolbarSearch);
        home.move_focus(Direction::Left);
        assert_eq!(home.focus(), &Focus::ToolbarSearch);

        home.move_focus(Direction::Down);
        assert_eq!(home.focus(), &target("favorites", Some("a")));
        home.move_focus(Direction::Up);
        assert_eq!(home.focus(), &Focus::ToolbarSearch);

        home.move_focus(Direction::Right);
        assert_eq!(home.focus(), &Focus::Toolbar);
        home.move_focus(Direction::Right);
        assert_eq!(home.focus(), &Focus::ToolbarSettings);
    }

    #[test]
    fn long_press_tracker_short_press_and_repeat_guard() {
        let mut tracker = LongPressTracker::new();
        assert!(!tracker.is_active());
        assert!(!tracker.is_suppressed());

        assert!(tracker.begin("card-a"));
        assert!(tracker.is_active());
        assert!(!tracker.begin("card-b"));

        assert_eq!(tracker.release(), Some("card-a"));
        assert!(!tracker.is_active());
        assert_eq!(tracker.release(), None);
    }

    #[test]
    fn long_press_tracker_fires_and_suppresses_until_release() {
        let mut tracker = LongPressTracker::new();
        assert!(tracker.begin("card-a"));

        assert!(!tracker.fire_long_press(&"card-b"));
        assert!(tracker.is_active());

        assert!(tracker.fire_long_press(&"card-a"));
        assert!(!tracker.is_active());
        assert!(tracker.is_suppressed());
        assert!(!tracker.begin("card-a"));

        assert_eq!(tracker.release(), None);
        assert!(!tracker.is_suppressed());
        assert!(tracker.begin("card-a"));
    }

    #[test]
    fn long_press_tracker_cancel_vs_reset() {
        let mut tracker = LongPressTracker::new();
        tracker.begin("card-a");
        tracker.cancel();
        assert!(!tracker.is_active());
        assert_eq!(tracker.release(), None);

        tracker.begin("card-a");
        assert!(tracker.fire_long_press(&"card-a"));
        tracker.cancel();
        assert!(tracker.is_suppressed());
        tracker.reset();
        assert!(!tracker.is_suppressed());
        assert!(!tracker.is_active());
    }
}
