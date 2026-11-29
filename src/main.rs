//! zj-sidebar: a vertical, directory-grouped tab list (`mode "tabs"`), a toggleable
//! git + agent-session panel (`mode "panel"`), and two floating overlays: a side-by-side
//! diff (`mode "diff"`) and an IDEA-style Git Log window (`mode "log"`).

/// Trace to zellij's log (plugin stderr) when built with `--features debug-log`; compiled out
/// otherwise. Each line carries the plugin id and the client this copy of the plugin serves.
#[macro_export]
macro_rules! trace {
    ($shared:expr, $($arg:tt)*) => {
        if cfg!(feature = "debug-log") {
            let ms = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_millis() % 100_000)
                .unwrap_or(0);
            eprintln!("ZJSB {:>5}.{:03} plugin={} client={} | {}", ms / 1000, ms % 1000, $shared.my_id, $shared.my_client, format!($($arg)*));
        }
    };
}

/// `trace!` for code that has no `Shared` at hand.
#[macro_export]
macro_rules! ztrace {
    ($($arg:tt)*) => {
        if cfg!(feature = "debug-log") {
            eprintln!("ZJSB | {}", format!($($arg)*));
        }
    };
}

mod commit;
mod diff;
mod diffparse;
mod git;
mod gitctl;
mod gitlog;
mod gitwin;
mod highlight;
mod panel;
mod recent;
mod sessions;
mod session_menu;
mod tabs;
mod tracking;
mod ui;
mod widgets;

use std::collections::{BTreeMap, HashMap};
use std::path::PathBuf;

use zellij_tile::prelude::*;

pub const TOGGLE_PIPE: &str = "toggle_panel";
/// focus the panel (open it if needed), or go back from it to the shell
pub const FOCUS_PIPE: &str = "focus_panel";
/// open the Git Log window for the focused shell's directory
pub const LOG_PIPE: &str = "git_log";
/// open the window of the newest agent sessions of any directory
pub const RECENT_PIPE: &str = "recent_sessions";

const CWD_RETRY_MS: u128 = 30_000;

fn now_ms() -> u128 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0)
}

/// zellij may report cwds with a trailing separator (`C:\dir\`); drop it.
fn clean_cwd(p: PathBuf) -> PathBuf {
    let s = ui::shell_path(&p.to_string_lossy());
    let t = s.trim_end_matches(['/', '\\']);
    if t.is_empty() || t.ends_with(':') { PathBuf::from(s) } else { PathBuf::from(t) }
}

#[derive(Default, PartialEq, Eq, Debug)]
enum Mode {
    #[default]
    Tabs,
    Panel,
    Diff,
    Log,
    Recent,
    Tracking,
}

/// Session-wide facts both modes need.
#[derive(Default)]
pub struct Shared {
    pub config: BTreeMap<String, String>,
    pub permitted: bool,
    pub my_id: u32,
    /// zellij runs a separate copy of every plugin for each attached client; this is ours
    pub my_client: ClientId,
    /// Our client left the session. zellij keeps a departed client's plugin copies loaded and
    /// still sends them keybinding pipes and timers, but no more tab/pane updates, so this copy
    /// only sees a frozen session. It must not act on it (that left empty placeholder panes)
    /// and stops its refresh timer (the departed copies' polling piled up).
    pub client_gone: bool,
    last_alive_check: u128,
    pub tabs: Vec<TabInfo>,
    pub panes: PaneManifest,
    /// Publish position changes together, regardless of which update arrives first.
    pending_panes: Option<PaneManifest>,
    pending_tabs: Option<Vec<TabInfo>>,
    /// Last focused terminal by stable tab ID, including when focus moves to a panel.
    main_panes: HashMap<usize, u32>,
    /// terminal pane id -> last known cwd
    pub cwds: HashMap<u32, PathBuf>,
    /// Effective agent session cwd, kept separate from the terminal's own cwd.
    pub agent_cwds: HashMap<u32, PathBuf>,
    /// terminal pane id -> when the last cwd lookup for it failed (ms since epoch)
    pub cwd_failed: HashMap<u32, u128>,
}

impl Shared {
    fn update_layout(&mut self, event: &Event) -> bool {
        match event {
            Event::PaneUpdate(manifest) => {
                self.pending_panes = Some(manifest.clone());
            }
            Event::TabUpdate(tabs) => {
                if self.pending_panes.is_none() && same_tab_positions(&self.tabs, tabs) {
                    self.tabs = tabs.clone();
                    return true;
                }
                self.pending_tabs = Some(tabs.clone());
            }
            _ => return true,
        }
        let (Some(tabs), Some(panes)) = (&self.pending_tabs, &self.pending_panes) else {
            return false;
        };
        if tabs.len() != panes.panes.len() || tabs.iter().any(|t| !panes.panes.contains_key(&t.position)) {
            return false;
        }
        self.tabs = self.pending_tabs.take().unwrap();
        self.panes = self.pending_panes.take().unwrap();
        self.main_panes.retain(|id, _| self.tabs.iter().any(|t| t.tab_id == *id));
        for tab in &self.tabs {
            if let Some(pane) = self.panes.panes[&tab.position].iter().find(|p| p.is_focused && Self::is_main_terminal(p)) {
                self.main_panes.insert(tab.tab_id, pane.id);
            }
        }
        true
    }

    pub fn my_tab(&self) -> Option<usize> {
        self.panes.panes.iter().find_map(|(pos, panes)| {
            panes
                .iter()
                .any(|p| p.is_plugin && p.id == self.my_id)
                .then_some(*pos)
        })
    }

    pub fn my_pane(&self) -> Option<&PaneInfo> {
        self.panes
            .panes
            .values()
            .flatten()
            .find(|p| p.is_plugin && p.id == self.my_id)
    }

    pub fn tab_at(&self, pos: usize) -> Option<&TabInfo> {
        self.tabs.iter().find(|t| t.position == pos)
    }

    pub fn my_tab_active(&self) -> bool {
        self.my_tab()
            .and_then(|p| self.tab_at(p))
            .is_some_and(|t| t.active)
    }

    /// Keybinding and CLI pipes reach this tab's copy once per attached client and don't
    /// say which client sent them. Of the clients looking at this tab, only the copy of the
    /// lowest client id acts, so a second client (another terminal, a web view) doesn't
    /// make every action happen twice.
    /// Whether zellij still knows our client. A client that left has no active tab, and
    /// zellij answers "Client … not found"; any other error (a timeout) proves nothing.
    pub fn client_alive() -> bool {
        match get_focused_pane_info() {
            Ok(_) => true,
            Err(e) => !e.contains("not found"),
        }
    }

    pub fn leads_my_tab(&self) -> bool {
        self.my_tab()
            .and_then(|p| self.tab_at(p))
            .is_none_or(|t| t.other_focused_clients.iter().all(|c| *c > self.my_client))
    }

    fn is_main_terminal(p: &PaneInfo) -> bool {
        !p.is_plugin && !p.is_floating && !p.is_suppressed && p.is_selectable
            && p.title != tabs::PLACEHOLDER_TITLE
    }

    /// Keep the last focused terminal when focus is on a plugin or another tab.
    pub fn main_pane(&self, pos: usize) -> Option<&PaneInfo> {
        let panes = self.panes.panes.get(&pos)?;
        let remembered = self.tab_at(pos).and_then(|tab| self.main_panes.get(&tab.tab_id));
        let terms = panes.iter().filter(|p| Self::is_main_terminal(p));
        terms.clone().find(|p| p.is_focused)
            .or_else(|| terms.clone().find(|p| Some(&p.id) == remembered))
            .or_else(|| terms.min_by_key(|p| p.id))
    }

    /// Cached cwd of a terminal pane, asking zellij when unknown (or when `fresh`). A lookup
    /// that fails (zellij answers GetPaneCwd with a 100 ms timeout when it is busy) is not
    /// repeated for CWD_RETRY_MS: every render asks for every tab, so retrying each time
    /// stalls this plugin and floods the server.
    pub fn cwd_of(&mut self, pane: u32, fresh: bool) -> Option<PathBuf> {
        self.lookup_cwd(pane, fresh, false)
    }

    /// Like `cwd_of(pane, true)` but for an action the user just asked for: always tries.
    pub fn cwd_now(&mut self, pane: u32) -> Option<PathBuf> {
        self.lookup_cwd(pane, true, true)
    }

    pub fn project_cwd(&mut self, pane: u32, fresh: bool) -> Option<PathBuf> {
        self.agent_cwds.get(&pane).cloned().or_else(|| {
            if fresh { self.cwd_now(pane) } else { self.cwd_of(pane, false) }
        }).map(clean_cwd)
    }

    fn lookup_cwd(&mut self, pane: u32, fresh: bool, force: bool) -> Option<PathBuf> {
        if fresh || !self.cwds.contains_key(&pane) {
            if !self.permitted {
                return self.cwds.get(&pane).cloned();
            }
            let now = now_ms();
            let backing_off = self.cwd_failed.get(&pane).is_some_and(|t| now.saturating_sub(*t) < CWD_RETRY_MS);
            if force || !backing_off {
                match get_pane_cwd(PaneId::Terminal(pane)) {
                    Ok(cwd) => {
                        self.cwd_failed.remove(&pane);
                        self.cwds.insert(pane, clean_cwd(cwd));
                    }
                    Err(_) => {
                        self.cwd_failed.insert(pane, now);
                    }
                }
            }
        }
        self.cwds.get(&pane).cloned()
    }

    pub fn cfg(&self, key: &str) -> Option<&str> {
        self.config.get(key).map(String::as_str).filter(|s| !s.is_empty())
    }
}

fn same_tab_positions(a: &[TabInfo], b: &[TabInfo]) -> bool {
    a.len() == b.len() && a.iter().all(|tab| {
        b.iter().any(|other| other.tab_id == tab.tab_id && other.position == tab.position)
    })
}

#[derive(Default)]
struct State {
    mode: Mode,
    shared: Shared,
    tabs: tabs::TabsView,
    panel: panel::Panel,
    diff: diff::DiffView,
    log: gitwin::GitWin,
    recent: recent::RecentWin,
    tracking: tracking::TrackingWin,
    tracker: tracking::Tracker,
}

impl State {
    fn dispatch(&mut self, event: &Event) -> bool {
        let tracking_changed = self.tracker.result(&mut self.shared, event);
        if matches!(self.mode, Mode::Tabs | Mode::Panel) && self.shared.permitted
            && matches!(event, Event::TabUpdate(_) | Event::PermissionRequestResult(_)) {
            self.tracker.request_sync(&self.shared);
        }
        if matches!(self.mode, Mode::Tabs | Mode::Panel) && self.shared.permitted
            && self.shared.my_tab_active() && !self.shared.client_gone
            && matches!(event, Event::Timer(_) | Event::TabUpdate(_)) {
            self.tracker.poll(&self.shared);
        }
        let render = match self.mode {
            Mode::Tabs => self.tabs.update(&mut self.shared, event),
            Mode::Panel => self.panel.update(&mut self.shared, event),
            Mode::Diff => self.diff.update(&mut self.shared, event),
            Mode::Log => self.log.update(&mut self.shared, event),
            Mode::Recent => self.recent.update(&mut self.shared, event),
            Mode::Tracking => self.tracking.update(&mut self.shared, event),
        };
        render || tracking_changed
    }
}

mod plugin_entry;

#[cfg(test)]
mod layout_tests {
    use super::*;

    #[test]
    fn agent_project_cwd_is_safe_for_new_powershell_tabs() {
        let mut shared = Shared::default();
        for (input, expected) in [
            // Claude currently reports ordinary drive paths; these stay intact.
            (r"C:\Work\MyProject", r"C:\Work\MyProject"),
            (r"\\?\C:\Work\MyProject", r"C:\Work\MyProject"),
            (r"Microsoft.PowerShell.Core\FileSystem::\\?\C:\Work\MyProject", r"C:\Work\MyProject"),
            (r"\\?\C:\", r"C:\"),
            (r"\\?\UNC\Server\Share\Project", r"\\Server\Share\Project"),
            ("/work/MyProject", "/work/MyProject"),
        ] {
            shared.agent_cwds.insert(1, PathBuf::from(input));
            assert_eq!(shared.project_cwd(1, false), Some(PathBuf::from(expected)));
        }
    }

    fn layout(ids: &[usize]) -> (Vec<TabInfo>, PaneManifest) {
        let tabs = ids.iter().enumerate().map(|(position, id)| TabInfo {
            position,
            tab_id: *id,
            name: format!("tab-{id}"),
            ..Default::default()
        }).collect();
        let panes = PaneManifest {
            panes: ids.iter().enumerate().map(|(position, id)| (position, vec![PaneInfo {
                id: *id as u32,
                is_selectable: true,
                ..Default::default()
            }])).collect(),
        };
        (tabs, panes)
    }

    #[test]
    fn reordered_tabs_keep_their_own_directories() {
        let (tabs, panes) = layout(&[10, 20, 30]);
        let mut shared = Shared { tabs, panes, ..Default::default() };
        for id in [10, 20, 30] {
            shared.cwds.insert(id, PathBuf::from(format!("/project-{id}")));
        }
        // Includes adjacent swaps, wraparound moves, and closing a tab (position compaction).
        for (ids, tabs_first) in [
            (&[20, 10, 30][..], false),
            (&[30, 20, 10][..], true),
            (&[20, 10][..], true),
        ] {
            let (tabs, panes) = layout(ids);
            let previous_tabs = shared.tabs.clone();
            let previous_panes = shared.panes.clone();
            let (first, second) = if tabs_first {
                (Event::TabUpdate(tabs), Event::PaneUpdate(panes.clone()))
            } else {
                (Event::PaneUpdate(panes.clone()), Event::TabUpdate(tabs))
            };
            assert!(!shared.update_layout(&first));
            assert_eq!(shared.tabs, previous_tabs);
            assert_eq!(shared.panes, previous_panes);
            assert!(shared.update_layout(&second));
            assert_eq!(shared.panes, panes);
            for tab in &shared.tabs {
                let pane = shared.main_pane(tab.position).unwrap();
                assert_eq!(pane.id as usize, tab.tab_id);
                assert_eq!(shared.cwds[&pane.id], PathBuf::from(format!("/project-{}", tab.tab_id)));
            }
        }
    }

    #[test]
    fn focus_loss_and_panel_placeholder_keep_the_last_terminal() {
        let mut shared = Shared::default();
        let (tabs, mut panes) = layout(&[4, 5]);
        panes.panes.get_mut(&0).unwrap().push(PaneInfo {
            id: 99, is_focused: true, is_selectable: true, ..Default::default()
        });
        shared.update_layout(&Event::PaneUpdate(panes.clone()));
        shared.update_layout(&Event::TabUpdate(tabs.clone()));
        assert_eq!(shared.main_pane(0).unwrap().id, 99);

        let terms = panes.panes.get_mut(&0).unwrap();
        terms[1].is_focused = false;
        terms.push(PaneInfo {
            id: 100, is_focused: true, is_selectable: true,
            title: tabs::PLACEHOLDER_TITLE.into(), ..Default::default()
        });
        shared.update_layout(&Event::PaneUpdate(panes.clone()));
        shared.update_layout(&Event::TabUpdate(tabs.clone()));
        assert_eq!(shared.main_pane(0).unwrap().id, 99);

        panes.panes.get_mut(&0).unwrap()[0].is_focused = true;
        shared.update_layout(&Event::PaneUpdate(panes));
        shared.update_layout(&Event::TabUpdate(tabs));
        assert_eq!(shared.main_pane(0).unwrap().id, 4);
    }

    #[test]
    fn initial_layout_is_published_with_the_tabs() {
        let mut shared = Shared::default();
        let (tabs, panes) = layout(&[4]);
        assert!(!shared.update_layout(&Event::PaneUpdate(panes.clone())));
        assert!(shared.panes.panes.is_empty());
        assert!(shared.update_layout(&Event::TabUpdate(tabs.clone())));
        assert_eq!(shared.tabs, tabs);
        assert_eq!(shared.panes, panes);
        // Tab-only updates (eg. bell changes) retain the current pane snapshot.
        shared.update_layout(&Event::TabUpdate(tabs));
        assert_eq!(shared.panes, panes);
    }
}

fn main() {
    std::panic::set_hook(Box::new(report_panic));
}

impl ZellijPlugin for State {
    fn load(&mut self, configuration: BTreeMap<String, String>) {
        self.mode = match configuration.get("mode").map(String::as_str) {
            Some("panel") => Mode::Panel,
            Some("diff") => Mode::Diff,
            Some("log") => Mode::Log,
            Some("recent") => Mode::Recent,
            Some("tracking") => Mode::Tracking,
            _ => Mode::Tabs,
        };
        self.shared.config = configuration;
        let ids = get_plugin_ids();
        self.shared.my_id = ids.plugin_id;
        self.shared.my_client = ids.client_id;
        trace!(self.shared, "load mode={:?} target_pane={:?} placeholder={:?}",
            self.shared.config.get("mode"), self.shared.config.get("target_pane"), self.shared.config.get("placeholder"));
        // Same list in every mode so a single grant covers the plugin file.
        request_permission(&[
            PermissionType::ReadApplicationState,
            PermissionType::ChangeApplicationState,
            PermissionType::RunCommands,
            PermissionType::FullHdAccess,
            PermissionType::WriteToStdin,
            PermissionType::OpenTerminalsOrPlugins,
            PermissionType::MessageAndLaunchOtherPlugins,
            PermissionType::ReadSessionEnvironmentVariables,
            PermissionType::ReadCliPipes,
            PermissionType::RunActionsAsUser,
            PermissionType::WriteToClipboard,
        ]);
        let mut events = vec![
            EventType::PermissionRequestResult,
            EventType::TabUpdate,
            EventType::PaneUpdate,
            EventType::Mouse,
            EventType::Timer,
            EventType::CwdChanged,
            EventType::RunCommandResult,
        ];
        if self.mode == Mode::Panel {
            events.extend([
                EventType::Key,
                EventType::PastedText,
                EventType::RunCommandResult,
                EventType::HostFolderChanged,
                EventType::FailedToChangeHostFolder,
            ]);
            self.panel.load(&self.shared);
        }
        if self.mode == Mode::Diff {
            // the overlay only needs input and its own git output (TabUpdate: see `update`)
            events = vec![
                EventType::PermissionRequestResult,
                EventType::TabUpdate,
                EventType::Key,
                EventType::Mouse,
                EventType::RunCommandResult,
            ];
            self.diff.load(&self.shared);
        }
        if self.mode == Mode::Recent {
            events = vec![
                EventType::PermissionRequestResult,
                EventType::TabUpdate,
                EventType::PaneUpdate,
                EventType::Key,
                EventType::PastedText,
                EventType::Mouse,
                EventType::RunCommandResult,
            ];
            self.recent.load(&self.shared);
        }
        if self.mode == Mode::Log {
            events = vec![
                EventType::PermissionRequestResult,
                EventType::TabUpdate,
                EventType::Key,
                EventType::Mouse,
                EventType::RunCommandResult,
            ];
            self.log.load(&self.shared);
        }
        if self.mode == Mode::Tracking {
            events = vec![EventType::PermissionRequestResult, EventType::TabUpdate,
                EventType::Key, EventType::Mouse, EventType::RunCommandResult];
            self.tracking.load(&self.shared);
        }
        subscribe(&events);
    }

    fn update(&mut self, event: Event) -> bool {
        trace!(self.shared, "update mode={:?} {}", self.mode, match &event {
            Event::RunCommandResult(c, o, e, ctx) => format!("RunCommandResult code={c:?} stdout={}B stderr={}B ctx={ctx:?}", o.len(), e.len()),
            Event::Key(k) => format!("Key {k:?}"),
            Event::Mouse(m) => format!("Mouse {m:?}"),
            e => format!("{:?}", EventType::from(e)),
        });
        // Some terminals (and ConPTY) deliver Enter as LF / CR with Ctrl: Ctrl+J / Ctrl+M.
        // (Alt+Enter, the commit message's new line, then arrives as Alt+Ctrl+J.)
        let event = match event {
            Event::Key(k)
                if matches!(k.bare_key, BareKey::Char('j') | BareKey::Char('m'))
                    && k.key_modifiers.contains(&KeyModifier::Ctrl)
                    && k.key_modifiers.iter().all(|m| matches!(m, KeyModifier::Ctrl | KeyModifier::Alt)) =>
            {
                let mut e = KeyWithModifier::new(BareKey::Enter);
                if k.key_modifiers.contains(&KeyModifier::Alt) {
                    e = e.with_alt_modifier();
                }
                Event::Key(e)
            }
            e => e,
        };
        let granted = matches!(event, Event::PermissionRequestResult(PermissionStatus::Granted));
        if self.shared.permitted {
            let now = now_ms();
            match &event {
                // A departed client's copy still gets its timer. Check at most every 5 s and,
                // once the client is gone, drop the tick so the timer is not re-armed.
                Event::Timer(_) if self.shared.client_gone => return false,
                Event::Timer(_) if now.saturating_sub(self.shared.last_alive_check) >= 5_000 => {
                    self.shared.last_alive_check = now;
                    if !Shared::client_alive() {
                        self.shared.client_gone = true;
                        trace!(self.shared, "client left the session: going dormant");
                        return false;
                    }
                }
                // updates only reach connected clients: zellij reused our client id, wake up
                Event::TabUpdate(_) | Event::PaneUpdate(_) if self.shared.client_gone && Shared::client_alive() => {
                    self.shared.client_gone = false;
                    self.shared.last_alive_check = now;
                    trace!(self.shared, "client is back: waking up");
                    set_timeout(2.0);
                }
                _ => {}
            }
        }
        if matches!(self.mode, Mode::Diff | Mode::Log | Mode::Tracking) {
            if let Event::TabUpdate(tabs) = &event {
                self.shared.tabs = tabs.clone();
            }
        } else if !self.shared.update_layout(&event) {
            return false;
        }
        if let Event::CwdChanged(PaneId::Terminal(id), cwd, _) = &event {
            self.shared.cwds.insert(*id, clean_cwd(cwd.clone()));
        }
        // The copies zellij starts for a client that attaches later can miss the Granted
        // event, which left them without cwds (one "…" group) and without the refresh timer.
        // zellij only delivers tab/pane updates once ReadApplicationState is granted, so
        // they prove the grant too. Run the one-time setup on whichever comes first, once.
        let mut render = false;
        if !self.shared.permitted && (granted || matches!(event, Event::TabUpdate(_) | Event::PaneUpdate(_))) {
            self.shared.permitted = true;
            render = self.dispatch(&Event::PermissionRequestResult(PermissionStatus::Granted));
        }
        if granted {
            return render; // handled above, or a repeat that must not start a second timer
        }
        self.dispatch(&event) || render
    }

    fn pipe(&mut self, msg: PipeMessage) -> bool {
        if let PipeSource::Cli(id) = &msg.source {
            if msg.name == "tracking_status" {
                cli_pipe_output(id, &(self.tracker.diagnostics(&self.shared) + "\n"));
                unblock_cli_pipe_input(id);
                return false;
            }
            unblock_cli_pipe_input(id);
        }
        if let Some(changed) = self.tracker.on_pipe(&mut self.shared, &msg) {
            return changed;
        }
        if self.mode != Mode::Tabs {
            return false;
        }
        let action = [TOGGLE_PIPE, FOCUS_PIPE, LOG_PIPE, RECENT_PIPE].contains(&msg.name.as_str());
        if action {
            let tab = self.shared.my_tab();
            let others = tab.and_then(|p| self.shared.tab_at(p)).map(|t| t.other_focused_clients.clone());
            trace!(self.shared, "pipe {} from {:?}: my_tab={:?} tab_active={} other_clients_on_tab={:?} leads={}",
                msg.name, msg.source, tab, self.shared.my_tab_active(), others, self.shared.leads_my_tab());
        }
        if action && !self.shared.leads_my_tab() {
            return false;
        }
        // a departed client's copy still receives keybinding pipes; its view is frozen
        if action && (self.shared.client_gone || !Shared::client_alive()) {
            trace!(self.shared, "pipe {}: skip, our client left the session", msg.name);
            return false;
        }
        if msg.name == TOGGLE_PIPE {
            self.tabs.toggle_panel(&mut self.shared);
            return false;
        }
        if msg.name == FOCUS_PIPE {
            self.tabs.focus_panel(&mut self.shared);
            return false;
        }
        if msg.name == LOG_PIPE {
            self.tabs.open_git_log(&mut self.shared);
            return false;
        }
        if msg.name == RECENT_PIPE {
            self.tabs.open_recent(&mut self.shared);
            return false;
        }
        let from = match msg.source {
            PipeSource::Plugin(id) => Some(id),
            _ => None,
        };
        self.tabs.on_message(from, &msg.name, msg.payload.as_deref())
    }

    fn render(&mut self, rows: usize, cols: usize) {
        trace!(self.shared, "render mode={:?} {rows}x{cols}", self.mode);
        match self.mode {
            Mode::Tabs => self.tabs.render(&mut self.shared, rows, cols),
            Mode::Panel => self.panel.render(&mut self.shared, rows, cols),
            Mode::Diff => self.diff.render(&mut self.shared, rows, cols),
            Mode::Log => self.log.render(&mut self.shared, rows, cols),
            Mode::Recent => self.recent.render(&mut self.shared, rows, cols),
            Mode::Tracking => self.tracking.render(rows, cols),
        }
    }
}
