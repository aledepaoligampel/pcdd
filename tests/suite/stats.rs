//! stats: what the logs of each client say about the sessions of the project.
use crate::support::*;
use serde_json::{json, Value};
use std::fs;
use std::path::{Path, PathBuf};

struct Logs {
    project: Project,
    root: String,
}

fn logs() -> Logs {
    let project = Project::installed();
    let folder = |name: &str| project.beside(name).to_str().unwrap().to_owned();
    let project = project.env("HOME", &folder("home")).env("CLAUDE_CONFIG_DIR", &folder("claude")).env("CODEX_HOME", &folder("codex"));
    Logs { root: project.root.to_str().unwrap().to_owned(), project }
}

fn save(path: PathBuf, items: &[Value]) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, items.iter().map(|item| format!("{item}\n")).collect::<String>() + "not json\n").unwrap();
}

fn usage(new: i64, read: i64, written: i64, out: i64) -> Value {
    json!({"input_tokens": new, "cache_read_input_tokens": read, "cache_creation_input_tokens": written, "output_tokens": out})
}

fn assistant(message: &str, stamp: &str, usage: Value, content: Value) -> Value {
    json!({"type": "assistant", "timestamp": stamp, "message": {"id": message, "model": "model-a", "content": content, "usage": usage}})
}

/// A record the client wrote itself, with empty counters.
fn synthetic(message: &str, stamp: &str, content: Value) -> Value {
    let mut item = assistant(message, stamp, usage(0, 0, 0, 0), content);
    item["message"]["model"] = json!("<synthetic>");
    item
}

impl Logs {
    /// A Claude log of a folder, stored under the name of another one if asked.
    fn claude_at(&self, name: &str, cwd: &str, folder: &str, session: &str, items: &[Value]) {
        let slug: String = folder.chars().map(|letter| if letter.is_ascii_alphanumeric() { letter } else { '-' }).collect();
        let items: Vec<Value> = items.iter().cloned().map(|mut item| {
            item["cwd"] = json!(cwd);
            item["sessionId"] = json!(session);
            item
        }).collect();
        save(self.project.beside("claude/projects").join(slug).join(name), &items);
    }

    fn claude(&self, name: &str, items: &[Value]) {
        let session = name.split('/').next().unwrap().trim_end_matches(".jsonl");
        self.claude_at(name, &self.root, &self.root, session, items);
    }

    fn codex(&self, name: &str, cwd: &Path, totals: &[Value], calls: &[&str]) {
        let line = |stamp: String, kind: &str, payload: Value| json!({"timestamp": stamp, "type": kind, "payload": payload});
        let mut items = vec![line("2026-12-02T09:00:00.000Z".into(), "session_meta", json!({"id": name, "cwd": cwd})),
                             line("2026-12-02T09:00:01.000Z".into(), "turn_context", json!({"model": "model-x"}))];
        items.extend(calls.iter().map(|call| {
            line("2026-12-02T09:00:02.000Z".into(), "response_item", json!({"type": "function_call", "arguments": call}))
        }));
        items.extend(totals.iter().enumerate().map(|(index, total)| {
            let info = if total.is_null() { Value::Null } else { json!({"total_token_usage": total}) };
            line(format!("2026-12-02T09:0{}:00.000Z", index + 1), "event_msg", json!({"type": "token_count", "info": info}))
        }));
        save(self.project.beside("codex/sessions/2026/12/02").join(format!("rollout-{name}.jsonl")), &items);
    }

    fn change(&self, name: &str) {
        self.project.put(&format!("pcdd/changes/{name}.md"), format!("# {name}\n"));
    }

    fn sessions(&self, args: &str) -> Vec<String> {
        field(&self.project.ok(args)["sessions"], "session")
    }
}

#[test]
fn claude_counts_each_request_once_and_keeps_the_provider_s_definitions() {
    let logs = logs();
    logs.change("demo-change");
    logs.change("only-mentioned");
    let mut first = usage(10, 1000, 200, 50);
    first["output_tokens_details"] = json!({"thinking_tokens": 20});
    let edit = json!([{"type": "tool_use", "id": "t1", "name": "Edit", "input": {
        "file_path": format!("{}/pcdd/changes/demo-change.md", logs.root),
        // A path of another project names no change of this one.
        "note": "/elsewhere/pcdd/changes/not-here.md"}}]);
    logs.claude("s1.jsonl", &[
        json!({"type": "user", "timestamp": "2026-12-01T10:00:00.000Z"}),
        // One response is logged once per content block, with the same usage each time.
        assistant("m1", "2026-12-01T10:00:05.000Z", first.clone(), json!([{"type": "text", "text": "see pcdd/changes/only-mentioned.md"}])),
        assistant("m1", "2026-12-01T10:00:06.000Z", first, edit),
        assistant("m2", "2026-12-01T10:05:00.000Z", usage(5, 2000, 0, 30), json!([])),
        synthetic("m3", "2026-12-01T10:06:00.000Z", json!([{"type": "tool_use", "id": "t2", "name": "Read", "input": {}}])),
    ]);
    let report = logs.project.ok("stats");
    assert_eq!(report["sessions"].as_array().unwrap().len(), 1);
    let row = &report["sessions"][0];
    assert_eq!(row["tokens"], json!({"input": 3215, "cached_input": 3000, "cache_write": 200, "output": 80, "reasoning": 20}));
    for (name, value) in [("client", json!("claude")), ("session", json!("s1")), ("agent", Value::Null), ("models", json!(["model-a"])),
                          ("requests", json!(2)), ("tool_calls", json!(2)), ("changes", json!(["demo-change"])),
                          ("started", json!("2026-12-01T10:00:00.000Z")), ("ended", json!("2026-12-01T10:06:00.000Z"))] {
        assert_eq!(row[name], value, "{name}");
    }
}

#[test]
fn subagents_have_rows_of_their_own_and_totals_add_up() {
    let logs = logs();
    logs.claude("s1.jsonl", &[assistant("m1", "2026-12-01T10:00:00.000Z", usage(1, 2, 3, 4), json!([]))]);
    let mut own = assistant("m9", "2026-12-01T10:01:00.000Z", usage(10, 20, 30, 40), json!([]));
    own["agentId"] = json!("a1");
    logs.claude("s1/subagents/agent-a1.jsonl", &[own]);
    logs.codex("c1", &logs.project.root, &[json!({"input_tokens": 500, "cached_input_tokens": 400, "output_tokens": 7,
                                                  "reasoning_output_tokens": 2, "total_tokens": 507})], &[]);
    let report = logs.project.ok("stats");
    let mut rows: Vec<String> = report["sessions"].as_array().unwrap().iter()
        .map(|row| format!("{} {} {}", row["client"], row["session"], row["agent"])).collect();
    rows.sort();
    assert_eq!(rows, [r#""claude" "s1" "a1""#, r#""claude" "s1" null"#, r#""codex" "c1" null"#]);
    let totals: Vec<Value> = report["totals"].as_array().unwrap().iter()
        .map(|total| json!([total["client"], total["sessions"], total["tokens"]["input"], total["tokens"]["cached_input"], total["tokens"]["output"]]))
        .collect();
    assert_eq!(json!(totals), json!([["claude", 2, 66, 22, 44], ["codex", 1, 500, 400, 7]]));
}

#[test]
fn codex_takes_the_running_total_and_does_not_add_the_cache_twice() {
    let logs = logs();
    logs.change("demo-change");
    logs.codex("c1", &logs.project.root, &[
        json!({"input_tokens": 100, "cached_input_tokens": 0, "output_tokens": 5, "reasoning_output_tokens": 1}), Value::Null,
        json!({"input_tokens": 900, "cached_input_tokens": 700, "output_tokens": 40, "reasoning_output_tokens": 9})],
        &[r#"{"cmd": "sed -n 1,5p pcdd/changes/demo-change.md"}"#]);
    logs.codex("c2", &logs.project.beside("elsewhere"), &[json!({"input_tokens": 9999, "output_tokens": 9999})], &[]);
    let report = logs.project.ok("stats");
    assert_eq!(field(&report["sessions"], "session"), ["c1"]);
    let row = &report["sessions"][0];
    // The provider did not report cache writes: unknown, not zero.
    assert_eq!(row["tokens"], json!({"input": 900, "cached_input": 700, "cache_write": null, "output": 40, "reasoning": 9}));
    assert_eq!(json!([row["models"], row["tool_calls"], row["changes"]]), json!([["model-x"], 1, ["demo-change"]]));
}

#[test]
fn a_session_without_counters_is_unknown_and_never_zero() {
    let logs = logs();
    logs.claude("s1.jsonl", &[synthetic("m1", "2026-12-01T10:00:00.000Z", json!([]))]);
    logs.codex("c1", &logs.project.root, &[Value::Null], &[]);
    let report = logs.project.ok("stats");
    let unknown = json!({"input": null, "cached_input": null, "cache_write": null, "output": null, "reasoning": null});
    for list in ["sessions", "totals"] {
        assert_eq!(report[list].as_array().unwrap().len(), 2);
        assert!(report[list].as_array().unwrap().iter().all(|row| row["tokens"] == unknown), "{}", report[list]);
    }
    assert!(report["totals"].as_array().unwrap().iter().all(|total| total["sessions"] == 1 && total["without_usage"] == 1));
    assert!(logs.project.human("stats").contains("1 without provider counters"));
    logs.claude("s1.jsonl", &[assistant("m1", "2026-12-01T10:00:00.000Z", usage(1, 1, 1, 1), json!([]))]);
    assert_eq!(logs.project.human("stats").matches("without provider counters").count(), 1);
}

#[test]
fn only_sessions_of_this_project_are_read() {
    let logs = logs();
    let other = logs.project.beside("project-other").to_str().unwrap().to_owned();
    let items = [assistant("m1", "2026-12-01T10:00:00.000Z", usage(1, 1, 1, 1), json!([]))];
    logs.claude_at("s2.jsonl", &other, &other, "s2", &items);
    // A session started in a subfolder belongs to the project; a folder that only shares the name does not.
    let inside = format!("{}/apps", logs.root);
    logs.claude_at("s3.jsonl", &inside, &inside, "s3", &items);
    logs.claude_at("s4.jsonl", &other, &logs.root, "s4", &items);
    assert_eq!(logs.sessions("stats"), ["s3"]);
}

#[test]
fn it_filters_by_change_and_by_date() {
    let logs = logs();
    let edit = |name: &str| json!([{"type": "tool_use", "id": name, "name": "Edit", "input": {"file_path": format!("pcdd/changes/{name}.md")}}]);
    logs.change("one");
    logs.change("two");
    logs.claude("s1.jsonl", &[assistant("m1", "2026-11-30T23:00:00.000Z", usage(1, 1, 1, 1), edit("one"))]);
    // The subagent never named the document, but its usage belongs to the session that did.
    let mut own = assistant("m8", "2026-11-30T23:01:00.000Z", usage(1, 1, 1, 1), json!([]));
    own["agentId"] = json!("a1");
    logs.claude("s1/subagents/agent-a1.jsonl", &[own]);
    logs.claude("s2.jsonl", &[assistant("m1", "2026-12-05T10:00:00.000Z", usage(1, 1, 1, 1), edit("two"))]);
    assert_eq!(field(&logs.project.ok("stats --change one")["sessions"], "agent"), ["null", "a1"]);
    assert_eq!(logs.sessions("stats --change one"), ["s1", "s1"]);
    assert_eq!(logs.sessions("stats --since 2026-12-01"), ["s2"]);
    for date in ["yesterday", "2026-13-45"] {
        assert_eq!(logs.project.fails(["stats", "--since", date])["error"]["code"], "invalid_state");
    }
}

#[test]
fn a_response_copied_into_a_resumed_session_counts_once() {
    let logs = logs();
    let first = assistant("m1", "2026-12-01T10:00:00.000Z", usage(10, 20, 30, 40), json!([{"type": "tool_use", "id": "t1", "name": "Read", "input": {}}]));
    let second = assistant("m2", "2026-12-01T10:01:00.000Z", usage(1, 2, 3, 4), json!([]));
    logs.claude("s1.jsonl", &[first.clone(), second.clone()]);
    // Resuming writes a new file that starts with the earlier responses.
    logs.claude("s2.jsonl", &[first.clone(), assistant("m3", "2026-12-02T09:00:00.000Z", usage(100, 0, 0, 5), json!([]))]);
    logs.claude("s3.jsonl", &[first.clone(), second.clone()]);
    // A copy that keeps the session of its original is still that one session.
    logs.claude_at("copy.jsonl", &logs.root, &logs.root, "s1", &[first, second]);
    let report = logs.project.ok("stats");
    let rows: Vec<Value> = report["sessions"].as_array().unwrap().iter()
        .map(|row| json!([row["session"], row["requests"], row["tool_calls"], row["tokens"]["input"], row["tokens"]["output"]])).collect();
    assert_eq!(json!(rows), json!([["s1", 2, 1, 66, 44], ["s2", 1, 0, 100, 5], ["s3", 0, 0, 0, 0]]));
    assert_eq!((&report["totals"][0]["tokens"]["input"], &report["totals"][0]["without_usage"]), (&json!(166), &json!(0)));
}

#[test]
fn csv_has_one_row_per_session_and_leaves_unknown_values_empty() {
    let logs = logs();
    logs.claude("s1.jsonl", &[assistant("m1", "2026-12-01T10:00:00.000Z", usage(1, 2, 3, 4), json!([]))]);
    logs.codex("c1", &logs.project.root, &[Value::Null], &[]);
    let text = logs.project.human("stats --csv");
    let rows: Vec<Vec<&str>> = text.lines().map(|line| line.split(',').collect()).collect();
    let column = |name: &str| rows[0].iter().position(|title| *title == name).unwrap();
    let shown: Vec<[&str; 3]> = rows[1..].iter().map(|row| ["client", "input", "output"].map(|name| row[column(name)])).collect();
    assert_eq!(shown, [["claude", "6", "4"], ["codex", "", ""]]);
}

#[test]
fn without_logs_it_says_which_sources_are_missing_and_writes_nothing() {
    let logs = logs();
    let before = logs.project.snapshot();
    let report = logs.project.ok("stats");
    assert_eq!((&report["sessions"], &report["totals"]), (&json!([]), &json!([])));
    assert_eq!(field(&report["sources"], "client"), ["claude", "codex", "antigravity"]);
    assert_eq!(field(&report["sources"], "status"), ["not_found", "not_found", "unsupported"]);
    assert!(logs.project.human("stats").contains("No sessions"));
    assert_eq!(logs.project.snapshot(), before);
}

#[test]
fn what_cannot_be_read_does_not_hide_the_rest() {
    let logs = logs();
    // Deeper than any limit made for documents written by hand.
    let deep = (0..200).fold(json!("end"), |inner, _| json!([inner]));
    logs.claude("s1.jsonl", &[assistant("m1", "2026-12-01T10:00:00.000Z", usage(1, 2, 3, 4),
                                        json!([{"type": "tool_use", "id": "t1", "name": "Write", "input": {"content": deep}}]))]);
    logs.codex("c1", &logs.project.root, &[json!({"input_tokens": 5, "output_tokens": 7})], &[]);
    let locked = logs.project.beside("codex/sessions/2025");
    fs::create_dir(&locked).unwrap();
    chmod(&locked, 0);
    let report = logs.project.ok("stats");
    assert_eq!(field(&report["sessions"], "session"), ["s1", "c1"]);
    assert_eq!((&report["sessions"][0]["tool_calls"], &report["sessions"][0]["tokens"]["input"]), (&json!(1), &json!(6)));
}
