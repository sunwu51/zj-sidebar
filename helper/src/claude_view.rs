//! Claude agent-view sessions run under a daemon, outside the viewer's process
//! tree. Resolve only a unique exact terminal-title match against its supported
//! `agents --json` inventory; never derive a directory from title text itself.
use serde_json::{Value, json};

pub fn inventory() -> Option<Value> {
    serde_json::from_str(&crate::tracking::agent_output(
        "claude",
        &["agents", "--json"],
    )?)
    .ok()
}

pub fn resolve(title: &str, inventory: &Value, live_pids: &[u32]) -> Option<Value> {
    let title = title.trim().trim_start_matches(|c: char| {
        c.is_whitespace()
            || matches!(c, '*' | '✳' | '✻' | '✽' | '✢' | '✶' | '✴')
            || ('\u{2800}'..='\u{28ff}').contains(&c)
    });
    if title.is_empty() {
        return None;
    }
    let mut matches = inventory.as_array()?.iter().filter(|v| {
        v["name"].as_str() == Some(title)
            && v["pid"]
                .as_u64()
                .and_then(|p| u32::try_from(p).ok())
                .is_some_and(|p| live_pids.contains(&p))
            && v["sessionId"].as_str().is_some_and(|s| !s.is_empty())
            && v["cwd"].as_str().is_some_and(|s| !s.is_empty())
    });
    let session = matches.next()?;
    if matches.next().is_some() {
        return None;
    }
    Some(
        json!({"kind":"claude", "pid":session["pid"], "id":session["sessionId"],
        "cwd":session["cwd"], "source":"claude-view", "depth":0}),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn daemon_session_outside_viewer_tree_follows_unique_live_title() {
        let sessions = json!([
            {"name":"old project","pid":100,"sessionId":"old","cwd":"C:/old"},
            {"name":"Webshell中文输入和光标闪烁","pid":200,"sessionId":"new","cwd":"C:/webshell"}
        ]);
        let resolved = resolve("✳ Webshell中文输入和光标闪烁", &sessions, &[100, 200]).unwrap();
        assert_eq!(resolved["id"], "new");
        assert_eq!(resolved["cwd"], "C:/webshell");
        assert_eq!(
            resolve("⠋ old project", &sessions, &[100, 200]).unwrap()["id"],
            "old"
        );
        assert!(resolve("Webshell中文输入", &sessions, &[100, 200]).is_none());
        assert!(resolve("✳ Webshell中文输入和光标闪烁", &sessions, &[100]).is_none());
    }
    #[test]
    fn ambiguous_names_do_not_assign_some_other_projects_directory() {
        let sessions = json!([
            {"name":"same","pid":1,"sessionId":"a","cwd":"/a"},
            {"name":"same","pid":2,"sessionId":"b","cwd":"/b"}
        ]);
        assert!(resolve("✳ same", &sessions, &[1, 2]).is_none());
    }
}
