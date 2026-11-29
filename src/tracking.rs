//! Optional tracking setup window and passive running-session polling.
use crate::Shared;
use crate::ui::{self, BOLD, CYAN, DIM, Line, RED, REVERSE};
use serde_json::Value;
use std::collections::{BTreeMap, HashMap};
use std::path::PathBuf;
use zellij_tile::prelude::*;

pub const SNAPSHOT_PIPE: &str = "zjsb_tracking_snapshot";
pub const REQUEST_PIPE: &str = "zjsb_tracking_request";

#[derive(Default)]
pub struct Tracker {
    helper: String,
    pids: HashMap<u32, u32>,
    pending: bool,
    started: u128,
    request: u64,
    revision: u128,
    requested_sync: bool,
}

fn time_ms() -> u128 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis()
}

impl Tracker {
    pub fn diagnostics(&self, shared: &Shared) -> String {
        serde_json::json!({"plugin": shared.my_id, "client": shared.my_client,
            "revision": self.revision.to_string(), "peers": Self::peers(shared),
            "url": shared.my_pane().and_then(|p| p.plugin_url.as_deref()),
            "cwds": shared.agent_cwds})
        .to_string()
    }

    fn peers(shared: &Shared) -> Vec<u32> {
        let Some(url) = shared.my_pane().and_then(|p| p.plugin_url.as_deref()) else {
            return Vec::new();
        };
        shared
            .panes
            .panes
            .values()
            .flatten()
            .filter(|p| p.is_plugin && p.id != shared.my_id && p.plugin_url.as_deref() == Some(url))
            .map(|p| p.id)
            .collect()
    }

    fn send(id: u32, name: &str, payload: String) {
        pipe_message_to_plugin(
            MessageToPlugin::new(name)
                .with_destination_plugin_id(id)
                .with_payload(payload),
        );
    }

    fn snapshot(&self, shared: &Shared) -> String {
        serde_json::json!({"revision": self.revision.to_string(), "cwds": shared.agent_cwds})
            .to_string()
    }

    pub fn request_sync(&mut self, shared: &Shared) {
        if self.requested_sync || shared.my_pane().is_none() {
            return;
        }
        let peers = Self::peers(shared);
        if peers.is_empty() {
            return;
        }
        self.requested_sync = true;
        for id in peers {
            Self::send(id, REQUEST_PIPE, String::new());
        }
    }

    pub fn on_pipe(&mut self, shared: &mut Shared, msg: &PipeMessage) -> Option<bool> {
        if ![SNAPSHOT_PIPE, REQUEST_PIPE].contains(&msg.name.as_str()) {
            return None;
        }
        let PipeSource::Plugin(id) = &msg.source else {
            return Some(false);
        };
        // Inactive-tab copies may not have received *any* PaneUpdate yet.
        // The active sender already targets peers from its own manifest; don't
        // discard its snapshot just because the receiver has no layout.
        // When our layout is available, also verify the sender against it.
        if *id == shared.my_id || (shared.my_pane().is_some() && !Self::peers(shared).contains(id))
        {
            return Some(false);
        }
        if msg.name == REQUEST_PIPE {
            if self.revision > 0 {
                Self::send(*id, SNAPSHOT_PIPE, self.snapshot(shared));
            }
            return Some(false);
        }
        let changed = self.receive(shared, msg.payload.as_deref().unwrap_or_default());
        Some(changed)
    }

    fn receive(&mut self, shared: &mut Shared, payload: &str) -> bool {
        let Ok(v) = serde_json::from_str::<Value>(payload) else {
            return false;
        };
        let Some(revision) = v["revision"].as_str().and_then(|r| r.parse::<u128>().ok()) else {
            return false;
        };
        let Some(cwds) = v["cwds"].as_object() else {
            return false;
        };
        let Some(cwds) = cwds
            .iter()
            .map(|(pane, path)| Some((pane.parse::<u32>().ok()?, PathBuf::from(path.as_str()?))))
            .collect::<Option<HashMap<_, _>>>()
        else {
            return false;
        };
        self.apply(shared, revision, cwds)
    }

    fn apply(&mut self, shared: &mut Shared, revision: u128, cwds: HashMap<u32, PathBuf>) -> bool {
        if revision <= self.revision {
            return false;
        }
        self.revision = revision;
        let changed = shared.agent_cwds != cwds;
        shared.agent_cwds = cwds;
        changed
    }

    pub fn poll(&mut self, shared: &Shared) {
        if time_ms().saturating_sub(self.started) < 2_000 {
            return;
        }
        if self.pending && time_ms().saturating_sub(self.started) < 15_000 {
            return;
        }
        if self.helper.is_empty() {
            self.helper = shared.cfg("helper").map(String::from).unwrap_or_else(|| {
                crate::panel::default_helper(&get_session_environment_variables())
            });
        }
        let live: Vec<u32> = shared
            .panes
            .panes
            .values()
            .flatten()
            .filter(|p| !p.is_plugin && !p.exited)
            .map(|p| p.id)
            .collect();
        self.pids.retain(|pane, _| live.contains(pane));
        for pane in live {
            if let std::collections::hash_map::Entry::Vacant(e) = self.pids.entry(pane)
                && let Ok(pid) = get_pane_pid(PaneId::Terminal(pane))
                && let Ok(pid) = u32::try_from(pid)
            {
                e.insert(pid);
            }
        }
        let panes: Vec<_> = shared
            .panes
            .panes
            .values()
            .flatten()
            .filter_map(|p| {
                Some(serde_json::json!({"root": self.pids.get(&p.id)?, "title": p.title}))
            })
            .collect();
        let args = [
            self.helper.clone(),
            "running-panes".into(),
            serde_json::to_string(&panes).unwrap(),
        ];
        self.request += 1;
        run_command(
            &args.iter().map(String::as_str).collect::<Vec<_>>(),
            BTreeMap::from([("tracking_poll".into(), self.request.to_string())]),
        );
        self.pending = true;
        self.started = time_ms();
    }

    pub fn result(&mut self, shared: &mut Shared, event: &Event) -> bool {
        let Event::RunCommandResult(code, out, _, ctx) = event else {
            return false;
        };
        if ctx.get("tracking_poll") != Some(&self.request.to_string()) {
            return false;
        }
        self.pending = false;
        if *code != Some(0) {
            return false;
        } // helper unavailable: keep last confirmed state
        let next = parse_running(&String::from_utf8_lossy(out), &self.pids);
        // An inactive tab can still finish an older request after another tab
        // has published a fresher snapshot. Do not let that response undo it.
        if self.started <= self.revision {
            return false;
        }
        let changed = self.apply(shared, self.started, next);
        for id in Self::peers(shared) {
            Self::send(id, SNAPSHOT_PIPE, self.snapshot(shared));
        }
        changed
    }
}

fn parse_running(out: &str, pids: &HashMap<u32, u32>) -> HashMap<u32, PathBuf> {
    let panes: HashMap<u32, u32> = pids.iter().map(|(pane, pid)| (*pid, *pane)).collect();
    let mut best = HashMap::<u32, (u64, u8, PathBuf)>::new();
    for v in out
        .lines()
        .filter_map(|l| serde_json::from_str::<Value>(l).ok())
    {
        let Some(pane) = v["root"]
            .as_u64()
            .and_then(|p| u32::try_from(p).ok())
            .and_then(|p| panes.get(&p))
        else {
            continue;
        };
        let Some(cwd) = v["cwd"].as_str().filter(|s| !s.is_empty()) else {
            continue;
        };
        let rank = match v["source"].as_str() {
            Some("hook") => 0,
            Some("native") => 1,
            _ => 2,
        };
        let depth = v["depth"].as_u64().unwrap_or(u64::MAX);
        let candidate = (depth, rank, PathBuf::from(cwd));
        // Main agent takes precedence over nested agents; for the same process prefer hooks.
        if best
            .get(pane)
            .is_none_or(|b| (candidate.0, candidate.1) < (b.0, b.1))
        {
            best.insert(*pane, candidate);
        }
    }
    best.into_iter()
        .map(|(pane, (_, _, cwd))| (pane, cwd))
        .collect()
}

const ACTIONS: &[(&str, &str, &str)] = &[
    ("Enable Claude Code", "install", "claude"),
    ("Enable Codex", "install", "codex"),
    ("Repair Claude Code", "repair", "claude"),
    ("Repair Codex", "repair", "codex"),
    ("Remove Claude Code hooks", "uninstall", "claude"),
    ("Remove Codex hooks", "uninstall", "codex"),
    ("Refresh status", "status", ""),
];

#[derive(Default)]
pub struct TrackingWin {
    helper: String,
    agents: Vec<Value>,
    selected: usize,
    busy: bool,
    message: String,
    error: bool,
    clicks: Vec<(usize, usize)>,
    requested: bool,
}

impl TrackingWin {
    pub fn load(&mut self, shared: &Shared) {
        self.helper = shared.cfg("helper").unwrap_or_default().into();
    }

    fn run(&mut self, action: &str, kind: &str) {
        if self.busy {
            return;
        }
        let mut args = vec![self.helper.as_str(), "tracking", action];
        if !kind.is_empty() {
            args.push(kind);
        }
        run_command(
            &args,
            BTreeMap::from([("tracking_setup".into(), action.into())]),
        );
        self.busy = true;
        self.message = "Working…".into();
        self.error = false;
    }

    fn activate(&mut self) {
        let (_, action, kind) = ACTIONS[self.selected];
        self.run(action, kind);
    }

    pub fn update(&mut self, _: &mut Shared, event: &Event) -> bool {
        match event {
            Event::PermissionRequestResult(PermissionStatus::Granted) if !self.requested => {
                self.requested = true;
                if self.helper.is_empty() {
                    self.helper =
                        crate::panel::default_helper(&get_session_environment_variables());
                }
                self.run("status", "");
                true
            }
            Event::RunCommandResult(code, out, err, ctx) if ctx.contains_key("tracking_setup") => {
                self.busy = false;
                self.error = *code != Some(0);
                if self.error {
                    self.message = String::from_utf8_lossy(err)
                        .split_whitespace()
                        .collect::<Vec<_>>()
                        .join(" ");
                } else if let Ok(v) = serde_json::from_slice::<Value>(out) {
                    self.agents = v["agents"].as_array().cloned().unwrap_or_default();
                    self.message = if ctx.get("tracking_setup").is_some_and(|a| a == "status") {
                        "Only Enable / Repair / Remove changes configuration.".into()
                    } else {
                        "Saved. Reload/restart the agent; Codex: review /hooks.".into()
                    };
                } else {
                    self.error = true;
                    self.message = "Invalid helper response; update zjsb-helper.".into();
                }
                true
            }
            Event::Key(k) => {
                match k.bare_key {
                    BareKey::Esc => close_self(),
                    BareKey::Up | BareKey::Char('k') => {
                        self.selected = self.selected.saturating_sub(1)
                    }
                    BareKey::Down | BareKey::Char('j') => {
                        self.selected = (self.selected + 1).min(ACTIONS.len() - 1)
                    }
                    BareKey::Enter => self.activate(),
                    _ => return false,
                }
                true
            }
            Event::Mouse(Mouse::LeftClick(row, _)) => {
                if let Ok(row) = usize::try_from(*row)
                    && let Some((_, index)) = self.clicks.iter().find(|(r, _)| *r == row)
                {
                    self.selected = *index;
                    self.activate();
                }
                true
            }
            _ => false,
        }
    }

    pub fn render(&mut self, rows: usize, cols: usize) {
        let mut lines = Vec::new();
        let line = |style: &str, text: &str| {
            let mut l = Line::new();
            l.push(style, &ui::truncate(text, cols));
            l
        };
        lines.push(line(BOLD, " Session tracking"));
        lines.push(line(DIM, " Enter/click: apply · Esc: close"));
        for a in &self.agents {
            let kind = a["kind"].as_str().unwrap_or("agent");
            let state = if a.get("error").is_some() {
                "configuration error"
            } else if a["disabled"].as_bool() == Some(true) {
                "hooks disabled in agent settings"
            } else if a["configured"].as_bool() != Some(true) {
                "not installed / needs repair"
            } else if a["observed_ms"].is_number() {
                "configured; report received"
            } else if kind == "codex" {
                "configured; review /hooks, then send a prompt"
            } else {
                "configured; awaiting first report (restart CC)"
            };
            lines.push(line(CYAN, &format!(" {kind}: {state}")));
            if let Some(version) = a["version"].as_str() {
                lines.push(line(DIM, &format!("   {version}")));
            }
            if let Some(err) = a["error"].as_str() {
                lines.push(line(RED, err));
            }
        }
        lines.push(line(
            DIM,
            " Backs up JSON; preserves your other settings/hooks.",
        ));
        lines.push(line(
            DIM,
            " Current user: Claude settings.json / Codex hooks.json.",
        ));
        lines.push(line(
            DIM,
            " No hooks: terminal/native/explicit resume fallback.",
        ));
        lines.push(Line::new());
        self.clicks.clear();
        let start = lines.len();
        for (i, (label, _, _)) in ACTIONS.iter().enumerate() {
            lines.push(line(
                if self.selected == i { REVERSE } else { "" },
                &format!(" {}{label}", if self.selected == i { "▸ " } else { "  " }),
            ));
        }
        lines.push(Line::new());
        lines.push(line(if self.error { RED } else { DIM }, &self.message));
        // Keep the selected action reachable in short floating windows.
        let offset = (start + self.selected + 2).saturating_sub(rows);
        for i in 0..ACTIONS.len() {
            if let Some(row) = (start + i).checked_sub(offset).filter(|r| *r < rows) {
                self.clicks.push((row, i));
            }
        }
        ui::print_lines(
            &lines.into_iter().skip(offset).collect::<Vec<_>>(),
            rows,
            cols,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn background_copy_without_layout_can_receive_a_plugin_snapshot() {
        let mut tracker = Tracker::default();
        let mut shared = Shared {
            my_id: 20,
            ..Default::default()
        };
        let mut msg = PipeMessage::new(
            PipeSource::Plugin(10),
            SNAPSHOT_PIPE,
            &Some(r#"{"revision":"200","cwds":{"6":"/webshell"}}"#.into()),
            &None,
            true,
        );
        assert!(shared.my_pane().is_none());
        assert_eq!(tracker.on_pipe(&mut shared, &msg), Some(true));
        assert_eq!(
            shared.project_cwd(6, false),
            Some(PathBuf::from("/webshell"))
        );
        msg.source = PipeSource::Cli("untrusted".into());
        msg.payload = Some(r#"{"revision":"300","cwds":{"6":"/wrong"}}"#.into());
        assert_eq!(tracker.on_pipe(&mut shared, &msg), Some(false));
        msg.source = PipeSource::Plugin(11);
        shared.panes.panes.insert(
            0,
            vec![
                PaneInfo {
                    id: 20,
                    is_plugin: true,
                    plugin_url: Some("zjsb".into()),
                    ..Default::default()
                },
                PaneInfo {
                    id: 11,
                    is_plugin: true,
                    plugin_url: Some("other".into()),
                    ..Default::default()
                },
            ],
        );
        assert_eq!(tracker.on_pipe(&mut shared, &msg), Some(false));
        assert_eq!(shared.agent_cwds[&6], PathBuf::from("/webshell"));
    }

    #[test]
    fn inactive_sidebar_receives_current_directories_before_focus_changes() {
        let mut active = Tracker::default();
        let mut active_shared = Shared::default();
        assert!(active.apply(
            &mut active_shared,
            200,
            HashMap::from([(6, PathBuf::from("/webshell"))])
        ));
        let mut inactive = Tracker::default();
        let mut inactive_shared = Shared::default();
        inactive_shared.cwds.insert(6, PathBuf::from("/zj-sidebar"));
        assert!(inactive.receive(&mut inactive_shared, &active.snapshot(&active_shared)));
        assert_eq!(
            inactive_shared.project_cwd(6, false),
            Some(PathBuf::from("/webshell"))
        );
        // A fresh, unchanged snapshot updates ordering without causing a redraw.
        assert!(!active.apply(
            &mut active_shared,
            201,
            HashMap::from([(6, PathBuf::from("/webshell"))])
        ));
        assert!(!inactive.receive(&mut inactive_shared, &active.snapshot(&active_shared)));
        assert_eq!(inactive.revision, 201);
    }

    #[test]
    fn older_peer_and_delayed_helper_cannot_restore_the_original_directory() {
        let mut tracker = Tracker {
            request: 1,
            started: 100,
            ..Default::default()
        };
        let mut shared = Shared::default();
        shared.cwds.insert(6, PathBuf::from("/zj-sidebar"));
        tracker.pids.insert(6, 60);
        assert!(tracker.apply(
            &mut shared,
            200,
            HashMap::from([(6, PathBuf::from("/webshell"))])
        ));
        assert!(!tracker.receive(
            &mut shared,
            r#"{"revision":"99","cwds":{"6":"/zj-sidebar"}}"#
        ));
        let event = Event::RunCommandResult(
            Some(0),
            br#"{"root":60,"cwd":"/zj-sidebar","source":"hook","depth":0}"#.to_vec(),
            Vec::new(),
            BTreeMap::from([("tracking_poll".into(), "1".into())]),
        );
        assert!(!tracker.result(&mut shared, &event));
        assert_eq!(
            shared.project_cwd(6, false),
            Some(PathBuf::from("/webshell"))
        );
        // A newer confirmed exit still clears the override, including on peers.
        assert!(tracker.receive(&mut shared, r#"{"revision":"300","cwds":{}}"#));
        assert_eq!(
            shared.project_cwd(6, false),
            Some(PathBuf::from("/zj-sidebar"))
        );
        assert!(!tracker.receive(&mut shared, r#"{"revision":"301","cwds":{"bad":4}}"#));
        assert_eq!(tracker.revision, 300);
    }

    #[test]
    fn running_directory_switch_and_exit() {
        let pids = HashMap::from([(7, 70)]);
        for dir in ["/a", "/b", "/a"] {
            let out =
                serde_json::json!({"root":70,"cwd":dir,"source":"hook","depth":1}).to_string();
            assert_eq!(parse_running(&out, &pids)[&7], PathBuf::from(dir));
        }
        assert!(parse_running("", &pids).is_empty());
        assert!(parse_running(r#"{"root":99,"cwd":"/wrong"}"#, &pids).is_empty());
    }
    #[test]
    fn main_agent_wins_over_nested_agent_and_hook_over_fallback() {
        let pids = HashMap::from([(7, 70)]);
        let out = [
            r#"{"root":70,"cwd":"/old","source":"argv","depth":1}"#,
            r#"{"root":70,"cwd":"/nested","source":"hook","depth":2}"#,
            r#"{"root":70,"cwd":"/current","source":"hook","depth":1}"#,
        ]
        .join("\n");
        assert_eq!(parse_running(&out, &pids)[&7], PathBuf::from("/current"));
    }
}
