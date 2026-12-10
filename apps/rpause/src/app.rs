//! The list: one item per program (running now, or paused), by kind; which
//! are ticked, what happened to each, the row selected and the scroll.

use crate::category::Category;
use crate::model::Group;
use crate::state::{Mode, Paused};
use std::collections::HashSet;
use std::path::PathBuf;

/// What happened to a program.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub enum Status {
    #[default]
    Running,
    /// Being closed, suspended or started again now.
    Working,
    /// Closed by rpause: to start again.
    Closed,
    /// Suspended by rpause: to let run again.
    Suspended,
    /// Asked to close, it did not (it asks something, such as whether to
    /// save): it runs still.
    NotClosed,
    /// Started again, or let run again.
    Restarted,
    /// Something did not work; why.
    Failed(String),
}

impl Status {
    /// Paused now (shown red).
    pub fn paused(&self) -> bool {
        matches!(self, Status::Closed | Status::Suspended)
    }
}

/// A program, as one row of the list.
#[derive(Clone, Debug)]
pub struct Item {
    pub key: String,
    pub name: String,
    pub path: PathBuf,
    pub category: Category,
    /// Its processes running now (a suspended program's too).
    pub group: Option<Group>,
    /// What rpause saved of it when it paused it.
    pub paused: Option<Paused>,
    pub ticked: bool,
    pub status: Status,
}

impl Item {
    /// It can be ticked: it is paused (to start again), or it runs and
    /// rpause has the rights to close it.
    pub fn tickable(&self) -> bool {
        self.paused.is_some() || self.group.as_ref().is_some_and(|g| !g.locked)
    }

    /// It runs and is not paused: it can be closed or suspended.
    pub fn can_pause(&self) -> bool {
        self.paused.is_none() && self.group.as_ref().is_some_and(|g| !g.locked) && self.status != Status::Working
    }

    pub fn memory(&self) -> u64 {
        self.group.as_ref().map_or(0, |g| g.memory())
    }

    pub fn processes(&self) -> usize {
        self.group.as_ref().map_or(0, |g| g.procs.len())
    }

    /// A service of Windows (running now, or stopped by rpause).
    pub fn service(&self) -> bool {
        self.category == Category::Services
    }

    /// What its tick is remembered by: a program by its executable (the
    /// same program elsewhere ticks too), a service by its key.
    fn tick_name(&self) -> String {
        if self.service() {
            return self.key.clone();
        }
        self.path.file_name().map(|n| n.to_string_lossy().to_lowercase()).unwrap_or_default()
    }
}

/// The command lines of a program's processes: (process, how it was started).
pub type Launches = Vec<(u32, Option<rt_sys::procs::Launch>)>;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Row {
    Category(Category),
    Item(usize),
}

/// The work under way.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Busy {
    /// What is done: 0 closing, 1 suspending, 2 starting again, 3 ending.
    pub what: u8,
    pub done: usize,
    pub total: usize,
    /// The program now.
    pub name: String,
    /// Where the turning arc is, 0..1.
    pub phase: f32,
}

#[derive(Default)]
pub struct App {
    pub items: Vec<Item>,
    /// The rows of the programs, then (from `split`) those of the services.
    pub rows: Vec<Row>,
    /// Where the services' rows start (`rows.len()` when there are none).
    pub split: usize,
    pub sel: Option<usize>,
    /// The first program's row shown, and the first service's (counted from `split`).
    pub scroll: usize,
    pub service_scroll: usize,
    pub details_scroll: f32,
    pub busy: Option<Busy>,
    /// A line for the status bar, until the next action.
    pub note: Option<String>,
    /// Programs without a window, of no known kind, are shown too.
    pub show_background: bool,
    /// The services of Windows are listed (in a pane of their own, only as
    /// administrator).
    pub show_services: bool,
    /// rpause runs as administrator: the services can be listed.
    pub admin: bool,
    /// The programs started again since they were paused: shown green.
    pub restarted: HashSet<String>,
    /// The command lines of the program selected, read when it was selected:
    /// (its key, (process, how it was started)).
    pub launches: Option<(String, Launches)>,
    /// The rows each list shows at once (set by the window when it lays out).
    pub page: usize,
    pub service_page: usize,
    /// The keys ticked, kept through refreshes.
    ticks: HashSet<String>,
}

impl App {
    /// A list that ticks these programs (keys or executables' names) when they appear.
    pub fn new(ticked: &[String], show_background: bool, show_services: bool) -> App {
        App { ticks: ticked.iter().map(|t| t.to_lowercase()).collect(), show_background, show_services, ..App::default() }
    }

    /// Fills the list again from the programs running now and those paused;
    /// the ticks, the statuses and the row selected stay with their programs.
    pub fn refresh(&mut self, groups: Vec<Group>, paused: &[Paused], names: &mut dyn FnMut(&str, &std::path::Path) -> String) {
        let selected = self.selected_item().map(|it| it.key.clone());
        let old: Vec<Item> = std::mem::take(&mut self.items);
        let status_of = |key: &str| old.iter().find(|it| it.key == key).map(|it| it.status.clone());
        let mut items: Vec<Item> = Vec::new();
        for g in groups {
            let paused = paused.iter().find(|p| p.key == g.key).cloned();
            let name = match (&paused, &g.service) {
                (Some(p), _) => p.name.clone(),
                (None, Some(s)) => s.display.clone(),
                (None, None) => names(&g.key, &g.path),
            };
            items.push(Item {
                key: g.key.clone(),
                name,
                path: g.path.clone(),
                category: paused.as_ref().map_or(g.category, |p| p.category),
                group: Some(g),
                paused,
                ticked: false,
                status: Status::Running,
            });
        }
        for p in paused {
            if !items.iter().any(|it| it.key == p.key) {
                items.push(Item {
                    key: p.key.clone(),
                    name: p.name.clone(),
                    path: p.path.clone(),
                    category: p.category,
                    group: None,
                    paused: Some(p.clone()),
                    ticked: false,
                    status: Status::Running,
                });
            }
        }
        for it in &mut items {
            it.status = match (&it.paused, status_of(&it.key)) {
                (Some(p), _) if p.mode == Mode::Suspended => Status::Suspended,
                // Asked to close and not ended yet: closing, or asking something.
                (Some(p), _) if it.group.as_ref().is_some_and(|g| crate::model::still_closing(p, g)) => Status::NotClosed,
                (Some(_), _) => Status::Closed,
                (None, Some(s @ (Status::NotClosed | Status::Failed(_)))) => s,
                (None, _) if self.restarted.contains(&it.key) => Status::Restarted,
                _ => Status::Running,
            };
            it.ticked = it.tickable() && (self.ticks.contains(&it.key) || self.ticks.contains(&it.tick_name()));
        }
        items.sort_by(|a, b| (a.category, a.name.to_lowercase(), &a.key).cmp(&(b.category, b.name.to_lowercase(), &b.key)));
        self.items = items;
        self.rebuild_rows();
        self.sel = selected.and_then(|k| self.rows.iter().position(|r| matches!(r, Row::Item(i) if self.items[*i].key == k)));
        self.clamp_scroll();
    }

    /// Whether an item is in the list now.
    pub fn visible(&self, it: &Item) -> bool {
        if it.paused.is_some() || it.status != Status::Running {
            return true;
        }
        self.show_background || it.group.as_ref().is_some_and(|g| g.foreground())
    }

    /// The services have their pane (as administrator, when shown).
    pub fn services_pane(&self) -> bool {
        self.admin && self.show_services
    }

    pub fn rebuild_rows(&mut self) {
        let mut rows = Vec::new();
        // The programs, then the services (in their own pane, or none).
        let services: &[Category] = if self.services_pane() { &[Category::Services] } else { &[] };
        let kinds: Vec<Category> = Category::ALL.into_iter().filter(|&c| c != Category::Services).collect();
        let mut split = None;
        for (k, &c) in kinds.iter().chain(services).enumerate() {
            if k == kinds.len() {
                split = Some(rows.len());
            }
            let members: Vec<usize> =
                (0..self.items.len()).filter(|&i| self.items[i].category == c && self.visible(&self.items[i])).collect();
            if !members.is_empty() {
                rows.push(Row::Category(c));
                rows.extend(members.into_iter().map(Row::Item));
            }
        }
        self.split = split.unwrap_or(rows.len());
        self.rows = rows;
    }

    /// The row `r` is a service's (in the lower pane).
    pub fn in_services(&self, r: usize) -> bool {
        r >= self.split
    }

    pub fn set_show_background(&mut self, on: bool) {
        self.show_background = on;
        self.rows_changed();
    }

    pub fn set_show_services(&mut self, on: bool) {
        self.show_services = on;
        self.rows_changed();
    }

    pub fn set_admin(&mut self, on: bool) {
        self.admin = on;
        self.rows_changed();
    }

    /// The rows again, the selection on the same program.
    fn rows_changed(&mut self) {
        let selected = self.selected_item().map(|it| it.key.clone());
        self.rebuild_rows();
        self.sel = selected.and_then(|k| self.rows.iter().position(|r| matches!(r, Row::Item(i) if self.items[*i].key == k)));
        self.clamp_scroll();
    }

    /// The items of a kind shown now.
    pub fn category_items(&self, c: Category) -> Vec<usize> {
        self.rows
            .iter()
            .filter_map(|r| if let Row::Item(i) = r { Some(*i) } else { None })
            .filter(|&i| self.items[i].category == c)
            .collect()
    }

    /// (some ticked, all ticked) of the tickable items of a kind.
    pub fn category_tick(&self, c: Category) -> (bool, bool) {
        let items: Vec<&Item> = self.category_items(c).into_iter().map(|i| &self.items[i]).filter(|it| it.tickable()).collect();
        let n = items.iter().filter(|it| it.ticked).count();
        (n > 0, !items.is_empty() && n == items.len())
    }

    fn set_tick(&mut self, i: usize, on: bool) {
        let it = &mut self.items[i];
        if !it.tickable() {
            return;
        }
        it.ticked = on;
        if on {
            self.ticks.insert(it.key.clone());
        } else {
            self.ticks.remove(&it.key);
            self.ticks.remove(&it.tick_name());
        }
    }

    /// Unticks a program by its key, here and in the ticks kept through
    /// refreshes.
    pub fn untick(&mut self, key: &str) {
        if let Some(i) = self.items.iter().position(|it| it.key == key) {
            let name = self.items[i].tick_name();
            self.items[i].ticked = false;
            self.ticks.remove(&name);
        }
        self.ticks.remove(key);
    }

    /// The buttons of the kinds: ticks all of a kind, or unticks them when
    /// all were ticked. Programs paused are left as they are.
    pub fn toggle_category(&mut self, c: Category) {
        let items: Vec<usize> = self.category_items(c).into_iter().filter(|&i| self.items[i].can_pause()).collect();
        let on = !items.iter().all(|&i| self.items[i].ticked);
        for i in items {
            self.set_tick(i, on);
        }
    }

    pub fn toggle_row(&mut self, r: usize) {
        match self.rows.get(r).copied() {
            Some(Row::Item(i)) => {
                let on = !self.items[i].ticked;
                self.set_tick(i, on);
            }
            Some(Row::Category(c)) => {
                let on = !self.category_tick(c).1;
                for i in self.category_items(c) {
                    self.set_tick(i, on);
                }
            }
            None => {}
        }
    }

    pub fn tick_all(&mut self, on: bool) {
        for i in 0..self.items.len() {
            if self.rows.contains(&Row::Item(i)) || !on {
                self.set_tick(i, on);
            }
        }
    }

    /// The executables of the programs ticked (to tick them again next time).
    pub fn ticked_names(&self) -> Vec<String> {
        let mut out: Vec<String> =
            self.items.iter().filter(|it| it.ticked && it.paused.is_none()).map(Item::tick_name).filter(|n| !n.is_empty()).collect();
        out.sort();
        out.dedup();
        out
    }

    /// Programs ticked and running: what Kill and Suspend act on.
    pub fn to_pause(&self) -> Vec<usize> {
        self.ticked_running(false)
    }

    /// Services ticked and running: what Stop Services acts on.
    pub fn to_stop(&self) -> Vec<usize> {
        self.ticked_running(true)
    }

    fn ticked_running(&self, services: bool) -> Vec<usize> {
        (0..self.items.len())
            .filter(|&i| {
                let it = &self.items[i];
                it.service() == services && it.ticked && it.can_pause() && self.rows.contains(&Row::Item(i))
            })
            .collect()
    }

    /// What Restart acts on: the programs paused ticked, or all of them when
    /// none is ticked.
    pub fn to_restart(&self) -> Vec<usize> {
        self.paused_to_start(false)
    }

    /// What Restart Services acts on: the same, of the services stopped.
    pub fn to_restart_services(&self) -> Vec<usize> {
        self.paused_to_start(true)
    }

    fn paused_to_start(&self, services: bool) -> Vec<usize> {
        let paused: Vec<usize> =
            (0..self.items.len()).filter(|&i| self.items[i].paused.is_some() && self.items[i].service() == services).collect();
        let ticked: Vec<usize> = paused.iter().copied().filter(|&i| self.items[i].ticked).collect();
        if ticked.is_empty() {
            paused
        } else {
            ticked
        }
    }

    /// Ticked programs, running or asked to close without closing: what End
    /// Now acts on. Never a service: it is stopped through Windows.
    pub fn to_end(&self) -> Vec<usize> {
        (0..self.items.len())
            .filter(|&i| {
                let it = &self.items[i];
                it.ticked && !it.service() && it.group.as_ref().is_some_and(|g| !g.locked)
            })
            .collect()
    }

    pub fn paused_count(&self) -> usize {
        self.items.iter().filter(|it| it.paused.is_some()).count()
    }

    pub fn select(&mut self, r: usize) {
        if r < self.rows.len() {
            self.sel = Some(r);
            self.details_scroll = 0.0;
            self.ensure_visible();
        }
    }

    pub fn selected_item(&self) -> Option<&Item> {
        match self.rows.get(self.sel?)? {
            Row::Item(i) => self.items.get(*i),
            Row::Category(_) => None,
        }
    }

    pub fn move_sel(&mut self, by: isize) {
        if self.rows.is_empty() {
            return;
        }
        let cur = self.sel.map_or(-1, |s| s as isize);
        let next = (cur + by).clamp(0, self.rows.len() as isize - 1) as usize;
        self.select(next);
    }

    /// The row selected is in view, in its pane.
    fn ensure_visible(&mut self) {
        let Some(s) = self.sel else { return };
        let (s, scroll, page) = if self.in_services(s) {
            (s - self.split, &mut self.service_scroll, self.service_page.max(1))
        } else {
            (s, &mut self.scroll, self.page.max(1))
        };
        if s < *scroll {
            *scroll = s;
        } else if s >= *scroll + page {
            *scroll = s + 1 - page;
        }
    }

    /// Scrolls the programs' list.
    pub fn scroll_by(&mut self, by: isize) {
        let max = self.split.saturating_sub(self.page.max(1)) as isize;
        self.scroll = (self.scroll as isize + by).clamp(0, max.max(0)) as usize;
    }

    /// Scrolls the services' list.
    pub fn scroll_services_by(&mut self, by: isize) {
        let max = (self.rows.len() - self.split).saturating_sub(self.service_page.max(1)) as isize;
        self.service_scroll = (self.service_scroll as isize + by).clamp(0, max.max(0)) as usize;
    }

    fn clamp_scroll(&mut self) {
        self.scroll_by(0);
        self.scroll_services_by(0);
        if self.sel.is_some_and(|s| s >= self.rows.len()) {
            self.sel = None;
        }
    }

    pub fn progress(&self) -> f32 {
        self.busy.as_ref().map_or(0.0, |b| if b.total == 0 { 0.0 } else { b.done as f32 / b.total as f32 })
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::model::tests::{filter, proc};
    use crate::model::{group, Again};
    use rt_sys::procs::Launch;

    fn name(_: &str, p: &std::path::Path) -> String {
        crate::snapshot::plain_name(p)
    }

    fn procs() -> Vec<crate::model::Proc> {
        vec![
            proc(10, 2, r"C:\Program Files\Google\Chrome\Application\chrome.exe", true),
            proc(11, 10, r"C:\Program Files\Google\Chrome\Application\chrome.exe", false),
            proc(20, 2, r"C:\Program Files\Mozilla Firefox\firefox.exe", true),
            proc(30, 2, r"C:\Program Files\PowerShell\7\pwsh.exe", false),
            proc(40, 2, r"C:\Users\me\AppData\Local\Programs\Microsoft VS Code\Code.exe", true),
            proc(50, 2, r"C:\Program Files\Microsoft Office\root\Office16\WINWORD.EXE", true),
            proc(60, 2, r"C:\Users\me\AppData\Roaming\Spotify\Spotify.exe", true),
            proc(70, 2, r"C:\Users\me\tools\helper.exe", false),
            crate::model::Proc { elevated: true, ..proc(80, 2, r"C:\Tools\admin.exe", true) },
        ]
    }

    /// Chrome, Firefox, PowerShell, Code, Word, Spotify; a helper in the
    /// background and a program run as administrator.
    pub fn sample() -> App {
        let mut app = App::new(&["code.exe".into()], false, true);
        app.refresh(group(&procs(), &filter()), &[], &mut name);
        app
    }

    /// The browsers closed, as the page leaves them.
    pub fn pause_browsers(app: &mut App) {
        let mut paused = Vec::new();
        for i in app.to_pause() {
            let it = &app.items[i];
            if it.category != Category::Browsers {
                continue;
            }
            paused.push(Paused {
                key: it.key.clone(),
                name: it.name.clone(),
                path: it.path.clone(),
                category: it.category,
                mode: Mode::Closed,
                when: crate::state::now() - 120,
                pids: Vec::new(),
                again: vec![Again {
                    launch: Launch { command_line: format!("\"{}\" --restore-last-session", it.path.display()), dir: None },
                    parent: 2,
                    by: None,
                    rights: crate::model::Rights::User,
                }],
                service: None,
                dependents: Vec::new(),
            });
        }
        let still: Vec<_> = procs().into_iter().filter(|p| !p.name.starts_with("chrome") && !p.name.starts_with("firefox")).collect();
        app.refresh(group(&still, &filter()), &paused, &mut name);
    }

    /// Everything paused, started again.
    pub fn restart_all(app: &mut App) {
        for i in app.to_restart() {
            app.restarted.insert(app.items[i].key.clone());
        }
        app.refresh(group(&procs(), &filter()), &[], &mut name);
    }

    fn row_of(app: &App, exe: &str) -> usize {
        app.rows.iter().position(|r| matches!(r, Row::Item(i) if app.items[*i].path.ends_with(exe))).unwrap()
    }

    #[test]
    fn listed_by_kind_with_the_remembered_ticks() {
        let app = sample();
        let kinds: Vec<Category> = app.rows.iter().filter_map(|r| if let Row::Category(c) = r { Some(*c) } else { None }).collect();
        // The helper without a window is not listed; the administrator's program is.
        assert_eq!(kinds, [Category::Browsers, Category::Consoles, Category::Editors, Category::Office, Category::Media, Category::Other]);
        assert!(!app.items.iter().any(|it| it.path.ends_with("helper.exe") && app.visible(it)));
        let code = &app.items.iter().find(|it| it.path.ends_with("Code.exe")).unwrap();
        assert!(code.ticked);
        assert_eq!(app.to_pause().len(), 1);
        let admin = app.items.iter().find(|it| it.path.ends_with("admin.exe")).unwrap();
        assert!(!admin.tickable());
        let mut app = app;
        app.set_show_background(true);
        assert!(app.rows.iter().any(|r| matches!(r, Row::Item(i) if app.items[*i].path.ends_with("helper.exe"))));
    }

    #[test]
    fn the_kinds_tick_and_untick() {
        let mut app = sample();
        app.toggle_category(Category::Browsers);
        assert_eq!(app.category_tick(Category::Browsers), (true, true));
        assert_eq!(app.to_pause().len(), 3);
        app.toggle_category(Category::Browsers);
        assert_eq!(app.category_tick(Category::Browsers), (false, false));
        // The administrator's program is never ticked.
        app.toggle_category(Category::Other);
        assert_eq!(app.category_tick(Category::Other), (false, false));
        // Its heading ticks all the kind.
        let r = app.rows.iter().position(|r| *r == Row::Category(Category::Browsers)).unwrap();
        app.toggle_row(r);
        assert_eq!(app.category_tick(Category::Browsers), (true, true));
        app.tick_all(false);
        assert!(app.to_pause().is_empty());
        app.tick_all(true);
        assert_eq!(app.to_pause().len(), 6);
    }

    #[test]
    fn ticks_and_selection_stay_through_a_refresh() {
        let mut app = sample();
        app.toggle_category(Category::Browsers);
        app.select(row_of(&app, "firefox.exe"));
        app.refresh(group(&procs(), &filter()), &[], &mut name);
        assert_eq!(app.category_tick(Category::Browsers), (true, true));
        assert!(app.selected_item().unwrap().path.ends_with("firefox.exe"));
        assert_eq!(app.ticked_names(), ["chrome.exe", "code.exe", "firefox.exe"]);
    }

    #[test]
    fn paused_programs_stay_listed_and_restart_takes_the_ticked_or_all() {
        let mut app = sample();
        app.toggle_category(Category::Browsers);
        pause_browsers(&mut app);
        let paused: Vec<&Item> = app.items.iter().filter(|it| it.paused.is_some()).collect();
        assert_eq!(paused.len(), 2);
        assert!(paused.iter().all(|it| it.status == Status::Closed && it.group.is_none() && it.ticked));
        // Paused, they are not closed again.
        assert_eq!(app.to_pause().len(), 1);
        assert_eq!(app.to_restart().len(), 2);
        // Only Firefox ticked: only Firefox starts again; none ticked: all.
        let chrome = row_of(&app, "chrome.exe");
        app.toggle_row(chrome);
        assert_eq!(app.to_restart().len(), 1);
        app.toggle_row(row_of(&app, "firefox.exe"));
        assert_eq!(app.to_restart().len(), 2);
        restart_all(&mut app);
        let firefox = app.items.iter().find(|it| it.path.ends_with("firefox.exe")).unwrap();
        assert_eq!(firefox.status, Status::Restarted);
        assert!(firefox.paused.is_none() && firefox.group.is_some());
        assert_eq!(app.paused_count(), 0);
        // Started again and unticked, it stays unticked through a refresh.
        let key = firefox.key.clone();
        app.toggle_row(row_of(&app, "firefox.exe"));
        app.refresh(group(&procs(), &filter()), &[], &mut name);
        assert!(app.items.iter().find(|it| it.key == key).unwrap().ticked);
        app.untick(&key);
        app.refresh(group(&procs(), &filter()), &[], &mut name);
        assert!(!app.items.iter().find(|it| it.key == key).unwrap().ticked);
    }

    /// A browser that takes longer to end than rpause waits (many tabs):
    /// it stays listed while it ends, and once it has ended it can be
    /// started again (it used to vanish from the list).
    #[test]
    fn a_program_slow_to_close_stays_to_start_again() {
        let mut app = sample();
        let it = app.items.iter().find(|it| it.path.ends_with("chrome.exe")).unwrap();
        let p = Paused {
            key: it.key.clone(),
            name: it.name.clone(),
            path: it.path.clone(),
            category: it.category,
            mode: Mode::Closed,
            when: 0,
            pids: vec![(10, Some(10)), (11, Some(11))],
            again: Vec::new(),
            service: None,
            dependents: Vec::new(),
        };
        let chrome = |app: &App| app.items.iter().find(|it| it.path.ends_with("chrome.exe")).cloned();
        // Still ending: the processes that were asked to close are there.
        app.refresh(group(&procs(), &filter()), std::slice::from_ref(&p), &mut name);
        let it = chrome(&app).unwrap();
        assert_eq!(it.status, Status::NotClosed);
        assert!(it.paused.is_some() && app.visible(&it));
        // Ended: listed, closed, to start again.
        let rest: Vec<_> = procs().into_iter().filter(|q| !q.name.starts_with("chrome")).collect();
        app.refresh(group(&rest, &filter()), std::slice::from_ref(&p), &mut name);
        let it = chrome(&app).unwrap();
        assert_eq!(it.status, Status::Closed);
        assert!(app.visible(&it));
        assert!(app.to_restart().iter().any(|&i| app.items[i].key == p.key));
        // Started by hand meanwhile (other processes): it runs again.
        let mut again = procs();
        again[0].started = Some(1000);
        again[1].started = Some(1001);
        app.refresh(group(&again, &filter()), std::slice::from_ref(&p), &mut name);
        assert_eq!(chrome(&app).unwrap().status, Status::Closed);
        assert!(chrome(&app).unwrap().group.is_some());
    }

    #[test]
    fn a_suspended_program_shows_suspended() {
        let mut app = sample();
        let it = app.items.iter().find(|it| it.path.ends_with("Spotify.exe")).unwrap();
        let p = Paused {
            key: it.key.clone(),
            name: it.name.clone(),
            path: it.path.clone(),
            category: it.category,
            mode: Mode::Suspended,
            when: 0,
            pids: vec![(60, Some(60))],
            again: Vec::new(),
            service: None,
            dependents: Vec::new(),
        };
        app.refresh(group(&procs(), &filter()), &[p], &mut name);
        let it = app.items.iter().find(|it| it.path.ends_with("Spotify.exe")).unwrap();
        assert_eq!(it.status, Status::Suspended);
        assert!(it.group.is_some() && !it.can_pause());
    }

    /// Services: a third party's, one of the safe ones of Windows, one of
    /// Windows that is not, and an antivirus.
    pub fn services() -> Vec<crate::model::Svc> {
        let svc = |name: &str, display: &str, path: &str, company: Option<&str>, pid: u32| crate::model::Svc {
            name: name.into(),
            display: display.into(),
            paused: false,
            can_pause: name == "AcmeUpdate",
            own_process: pid != 0,
            pid,
            path: PathBuf::from(crate::model::tests::native(path)),
            company: company.map(Into::into),
        };
        vec![
            svc("AcmeUpdate", "Acme Update Service", r"C:\Program Files\Acme\update.exe", Some("Acme Inc."), 90),
            svc("WSearch", "Windows Search", r"C:\Windows\system32\SearchIndexer.exe", Some("Microsoft Corporation"), 91),
            svc("RpcSs", "Remote Procedure Call (RPC)", r"C:\Windows\system32\svchost.exe", Some("Microsoft Corporation"), 0),
            svc(
                "VSSERV",
                "Bitdefender Security Service",
                r"C:\Program Files\Bitdefender\Bitdefender Security\vsserv.exe",
                Some("Bitdefender"),
                92,
            ),
        ]
    }

    /// The list with the services, rpause as administrator or not.
    pub fn with_services(admin: bool) -> App {
        let mut app = App::new(&[], false, true);
        app.admin = admin;
        let f = crate::model::Filter { admin, ..filter() };
        let mut groups = group(&procs(), &f);
        groups.extend(crate::model::service_groups(&services(), &procs(), &f));
        app.refresh(groups, &[], &mut name);
        app
    }

    #[test]
    fn services_are_listed_safely_and_only_an_administrator_ticks_them() {
        let app = with_services(false);
        let listed: Vec<&str> = app.items.iter().filter(|it| it.service()).map(|it| it.name.as_str()).collect();
        // Not the RPC of Windows, never the antivirus.
        assert_eq!(listed, ["Acme Update Service", "Windows Search"]);
        let acme = app.items.iter().find(|it| it.key == "service:acmeupdate").unwrap();
        assert!(!acme.tickable() && acme.category == Category::Services);
        // Without administrator rights the list is the programs' only.
        assert!(!app.services_pane() && app.split == app.rows.len());
        assert!(!app.rows.iter().any(|r| matches!(r, Row::Item(i) if app.items[*i].service())));
        let mut app = with_services(true);
        // As administrator, the services come after the programs, in their pane.
        assert!(app.services_pane() && app.split < app.rows.len());
        assert_eq!(app.rows[app.split], Row::Category(Category::Services));
        assert!(app.rows[..app.split].iter().all(|r| !matches!(r, Row::Item(i) if app.items[*i].service())));
        app.page = 2;
        app.service_page = 2;
        app.select(app.rows.len() - 1);
        assert_eq!((app.scroll, app.service_scroll), (0, 1));
        app.toggle_category(Category::Services);
        // Stop Services takes them; Kill and Suspend do not.
        assert_eq!(app.to_stop().len(), 2);
        assert!(app.to_pause().is_empty());
        // The administrator's own program can be ticked too, now.
        assert!(app.items.iter().find(|it| it.path.ends_with("admin.exe")).unwrap().tickable());
        // Remembered by its key, not by its executable; never ended at once.
        assert!(app.ticked_names().contains(&"service:wsearch".to_string()));
        assert!(app.to_end().iter().all(|&i| !app.items[i].service()));
        app.set_show_services(false);
        assert!(!app.rows.contains(&Row::Category(Category::Services)) && app.split == app.rows.len());
    }
}
