//! Usage statistics, read from the logs that each agent client already keeps. Never writes.
use crate::json::{dumps, loads, truthy, Style};
use crate::sys::{documents, env, fsdecode, invalid, listing, native, realpath, shown, Res};
use regex::Regex;
use serde_json::{json, Value};
use std::collections::{BTreeSet, HashMap, HashSet};
use std::path::{Path, PathBuf};

const FIELDS: [&str; 5] = ["input", "cached_input", "cache_write", "output", "reasoning"];
const COLUMNS: [&str; 9] = ["client", "session", "agent", "models", "started", "ended", "requests", "tool_calls", "changes"];

/// Counters in the order of FIELDS. One that is missing stays unknown: it never reads as zero.
type Tokens = [Option<u64>; 5];

struct Row {
    client: &'static str,
    session: String,
    agent: Option<String>,
    models: BTreeSet<String>,
    times: Vec<String>,
    requests: usize,
    tools: usize,
    tokens: Tokens,
    changes: BTreeSet<String>,
}

impl Row {
    fn ended(&self) -> &str {
        self.times.iter().max().map_or("", String::as_str)
    }

    fn started(&self) -> &str {
        self.times.iter().min().map_or("", String::as_str)
    }

    fn report(&self) -> Value {
        let tokens: serde_json::Map<String, Value> =
            FIELDS.iter().zip(self.tokens).map(|(field, value)| ((*field).to_owned(), json!(value))).collect();
        json!({"client": self.client, "session": self.session, "agent": self.agent, "models": self.models,
               "started": self.times.iter().min(), "ended": self.times.iter().max(), "requests": self.requests,
               "tool_calls": self.tools, "tokens": tokens, "changes": self.changes})
    }
}

/// Sum of what is known; unknown when nothing is.
fn add(values: impl IntoIterator<Item = Option<u64>>) -> Option<u64> {
    values.into_iter().flatten().fold(None, |sum, value| Some(sum.unwrap_or(0) + value))
}

/// JSON objects of a log, one per line. A line or a file that cannot be read is skipped.
fn records(path: &Path) -> Vec<u8> {
    std::fs::read(path).unwrap_or_default()
}

fn objects(data: &[u8]) -> impl Iterator<Item = Value> + '_ {
    data.split(|byte| *byte == b'\n').filter(|line| !line.is_empty()).filter_map(|line| {
        let value = match std::str::from_utf8(line) {
            Ok(_) => loads(line),
            Err(_) => loads(String::from_utf8_lossy(line).as_bytes()),
        };
        value.ok().filter(Value::is_object)
    })
}

fn within(root: &Path, folder: &Value) -> bool {
    let Some(folder) = folder.as_str().filter(|folder| !folder.is_empty()) else {
        return false;
    };
    let folder = PathBuf::from(native(folder));
    folder.starts_with(root) || realpath(&folder).starts_with(root)
}

fn named_changes(pattern: &Regex, value: &Value, changes: &mut BTreeSet<String>) {
    changes.extend(pattern.captures_iter(&dumps(value, Style::Spaced, true)).map(|found| found[1].to_owned()));
}

struct Session {
    session: String,
    agent: Option<String>,
    models: BTreeSet<String>,
    times: Vec<String>,
    used: HashMap<String, Value>,
    tools: HashSet<String>,
    changes: BTreeSet<String>,
}

fn stem(path: &Path) -> String {
    fsdecode(path.file_stem().unwrap_or_default())
}

fn claude_session(path: &Path, root: &Path, pattern: &Regex) -> Option<Session> {
    let (mut inside, mut session, mut agent) = (false, Value::Null, Value::Null);
    let mut found = Session { session: stem(path), agent: None, models: BTreeSet::new(), times: Vec::new(), used: HashMap::new(),
                              tools: HashSet::new(), changes: BTreeSet::new() };
    for item in objects(&records(path)) {
        if !inside {
            if let Some(folder) = item.get("cwd") {
                if !within(root, folder) {
                    return None;
                }
                inside = true;
            }
        }
        let kind = item["type"].as_str();
        // Attachments carried over from the parent session keep their old time.
        if let (Some("user" | "assistant"), Some(time)) = (kind, item["timestamp"].as_str()) {
            found.times.push(time.to_owned());
        }
        for (value, name) in [(&mut session, "sessionId"), (&mut agent, "agentId")] {
            if !truthy(value) {
                *value = item[name].clone();
            }
        }
        let message = &item["message"];
        if kind != Some("assistant") || !message.is_object() {
            continue;
        }
        // A record the client wrote itself carries tool calls, but its empty counters are not a response.
        if let Some(model) = message["model"].as_str().filter(|model| !model.starts_with('<')) {
            found.models.insert(model.to_owned());
            if message["usage"].is_object() {
                // A response is logged once per content block with the same usage: count it once.
                let id = if truthy(&message["id"]) { &message["id"] } else { &item["uuid"] };
                found.used.insert(id.to_string(), message["usage"].clone());
            }
        }
        for block in message["content"].as_array().into_iter().flatten() {
            if block["type"] == "tool_use" {
                found.tools.insert(block["id"].to_string());
                named_changes(pattern, &block["input"], &mut found.changes);
            }
        }
    }
    if let Some(session) = session.as_str() {
        found.session = session.to_owned();
    }
    found.agent = agent.as_str().map(str::to_owned);
    inside.then_some(found)
}

fn claude_files(root: &Path) -> Res<(PathBuf, Vec<PathBuf>)> {
    let base = home("CLAUDE_CONFIG_DIR", ".claude").join("projects");
    let slug: String = shown(root).chars().map(|letter| if letter.is_ascii_alphanumeric() { letter } else { '-' }).collect();
    let logs = |folder: &Path| {
        listing(folder).unwrap_or_default().into_iter().filter(|path| shown(path).ends_with(".jsonl"))
    };
    let mut files = Vec::new();
    for folder in listing(&base)? {
        let name = fsdecode(folder.file_name().unwrap_or_default());
        if folder.is_dir() && (name == slug || name.starts_with(&format!("{slug}-"))) {
            files.extend(logs(&folder));
            for session in listing(&folder).unwrap_or_default().iter().filter(|path| path.is_dir()) {
                files.extend(logs(&session.join("subagents")));
            }
        }
    }
    Ok((base, files))
}

fn home(variable: &str, folder: &str) -> PathBuf {
    match env(variable).filter(|path| !path.is_empty()) {
        Some(path) => PathBuf::from(native(&path)),
        None => std::env::home_dir().unwrap_or_default().join(folder),
    }
}

fn claude_rows(root: &Path, pattern: &Regex) -> Res<(PathBuf, Vec<Row>)> {
    let (base, files) = claude_files(root)?;
    let mut parsed: Vec<Session> = files.iter().filter_map(|path| claude_session(path, root, pattern)).collect();
    // A resumed or forked session starts its file with the earlier responses: each counts in the oldest file.
    parsed.sort_by_cached_key(|item| (item.times.iter().min().cloned().unwrap_or_default(), item.times.iter().max().cloned().unwrap_or_default(),
                                      item.session.clone(), item.agent.clone().unwrap_or_default()));
    let mut sessions: Vec<Session> = Vec::new();
    for item in parsed {
        // A copy can keep the session of its original: they are one row.
        match sessions.iter_mut().find(|first| first.session == item.session && first.agent == item.agent) {
            Some(first) => {
                first.used.extend(item.used);
                first.times.extend(item.times);
                first.models.extend(item.models);
                first.tools.extend(item.tools);
                first.changes.extend(item.changes);
            }
            None => sessions.push(item),
        }
    }
    let (mut seen, mut seen_tools, mut rows) = (HashSet::new(), HashSet::new(), Vec::new());
    for item in sessions {
        let any = !item.used.is_empty();
        let fresh: Vec<Value> = item.used.into_iter().filter(|(id, _)| seen.insert(id.clone())).map(|(_, usage)| usage).collect();
        let tools = item.tools.into_iter().filter(|id| seen_tools.insert(id.clone())).count();
        // When all of it was counted elsewhere, it is zero here, not unknown.
        let mut tokens: Tokens = if any && fresh.is_empty() { [Some(0), Some(0), Some(0), Some(0), None] } else { [None; 5] };
        for usage in &fresh {
            let (read, written) = (usage["cache_read_input_tokens"].as_u64(), usage["cache_creation_input_tokens"].as_u64());
            let one = [add([usage["input_tokens"].as_u64(), read, written]), // Reported apart from the cache.
                       read, written, usage["output_tokens"].as_u64(), usage["output_tokens_details"]["thinking_tokens"].as_u64()];
            for (total, value) in tokens.iter_mut().zip(one) {
                *total = add([*total, value]);
            }
        }
        rows.push(Row { client: "claude", session: item.session, agent: item.agent, models: item.models, times: item.times,
                        requests: fresh.len(), tools, tokens, changes: item.changes });
    }
    Ok((base, rows))
}

fn codex_session(path: &Path, root: &Path, pattern: &Regex) -> Option<Row> {
    let (mut inside, mut session, mut total) = (false, Value::Null, Value::Null);
    let mut row = Row { client: "codex", session: stem(path), agent: None, models: BTreeSet::new(), times: Vec::new(), requests: 0,
                        tools: 0, tokens: [None; 5], changes: BTreeSet::new() };
    for item in objects(&records(path)) {
        let (kind, payload) = (item["type"].as_str(), &item["payload"]);
        if !inside && matches!(kind, Some("session_meta" | "turn_context")) {
            if let Some(folder) = payload.get("cwd") {
                if !within(root, folder) {
                    return None;
                }
                inside = true;
            }
        }
        if let Some(time) = item["timestamp"].as_str() {
            row.times.push(time.to_owned());
        }
        if kind == Some("session_meta") {
            if !truthy(&session) {
                session = payload["id"].clone();
            }
        } else if let (Some("turn_context"), Some(model)) = (kind, payload["model"].as_str()) {
            row.models.insert(model.to_owned());
        } else if kind == Some("response_item") && payload["type"].as_str().is_some_and(|kind| kind.ends_with("_call")) {
            row.tools += 1;
            named_changes(pattern, payload, &mut row.changes);
        } else if payload["type"] == "token_count" && payload["info"]["total_token_usage"].is_object() {
            // A running total of the session: the last one is the session's usage.
            total = payload["info"]["total_token_usage"].clone();
            row.requests += 1;
        }
    }
    if let Some(session) = session.as_str() {
        row.session = session.to_owned();
    }
    // The input already includes the cached part.
    let names = ["input_tokens", "cached_input_tokens", "cache_write_input_tokens", "output_tokens", "reasoning_output_tokens"];
    row.tokens = names.map(|name| total[name].as_u64());
    inside.then_some(row)
}

/// A folder that cannot be read is skipped, like a file.
fn rollouts(folder: &Path, found: &mut Vec<PathBuf>) {
    for path in listing(folder).unwrap_or_default() {
        let name = fsdecode(path.file_name().unwrap_or_default());
        if name.starts_with("rollout-") && name.ends_with(".jsonl") {
            found.push(path);
        } else if path.is_dir() && !path.is_symlink() {
            rollouts(&path, found);
        }
    }
}

fn codex_rows(root: &Path, pattern: &Regex) -> (PathBuf, Vec<Row>) {
    let base = home("CODEX_HOME", ".codex").join("sessions");
    let mut files = Vec::new();
    rollouts(&base, &mut files);
    let rows = files.iter().filter_map(|path| codex_session(path, root, pattern)).collect();
    (base, rows)
}

pub fn stats_report(root: &Path, since: Option<&str>, change: Option<&str>) -> Res<Value> {
    if let Some(since) = since {
        let shape = Regex::new(r"\A\d{4}-\d{2}-\d{2}\z").expect("a valid pattern");
        if !shape.is_match(since) || chrono::NaiveDate::parse_from_str(since, "%Y-%m-%d").is_err() {
            return invalid("Invalid date; use YYYY-MM-DD");
        }
    }
    let pattern = Regex::new(r"pcdd/changes/([a-z0-9]+(?:-[a-z0-9]+)*)\.md").expect("a valid pattern");
    let known: BTreeSet<String> = documents(&root.join("pcdd").join("changes"))?.into_iter().collect();
    let (mut sessions, mut sources) = (Vec::new(), Vec::new());
    for (client, (base, rows)) in [("claude", claude_rows(root, &pattern)?), ("codex", codex_rows(root, &pattern))] {
        let status = if base.is_dir() { "read" } else { "not_found" };
        sources.push(json!({"client": client, "status": status, "path": shown(&base)}));
        for mut row in rows {
            // A path of another project can name a change that this one does not have.
            row.changes.retain(|name| known.contains(name));
            let day: String = row.ended().chars().take(10).collect();
            if !row.ended().is_empty() && since.is_none_or(|since| day.as_str() >= since) {
                sessions.push(row);
            }
        }
    }
    if let Some(change) = change.filter(|change| !change.is_empty()) {
        // A subagent rarely names the document: its usage belongs to the session that did.
        let linked: HashSet<(&str, String)> = sessions.iter().filter(|row| row.changes.contains(change))
            .map(|row| (row.client, row.session.clone())).collect();
        sessions.retain(|row| linked.contains(&(row.client, row.session.clone())));
    }
    // Its conversations are not kept in a documented text log with token counters.
    sources.push(json!({"client": "antigravity", "status": "unsupported", "path": null}));
    sessions.sort_by(|a, b| {
        let key = |row: &Row| (row.started().to_owned(), row.client, row.session.clone(), row.agent.clone().unwrap_or_default());
        key(a).cmp(&key(b))
    });
    let mut totals = Vec::new();
    for client in ["claude", "codex"] {
        let rows: Vec<&Row> = sessions.iter().filter(|row| row.client == client).collect();
        if rows.is_empty() {
            continue;
        }
        let tokens: serde_json::Map<String, Value> = FIELDS.iter().enumerate()
            .map(|(index, field)| ((*field).to_owned(), json!(add(rows.iter().map(|row| row.tokens[index]))))).collect();
        totals.push(json!({"client": client, "sessions": rows.len(),
                           "without_usage": rows.iter().filter(|row| row.tokens.iter().all(Option::is_none)).count(), "tokens": tokens}));
    }
    let sessions: Vec<Value> = sessions.iter().map(Row::report).collect();
    Ok(json!({"sessions": sessions, "totals": totals, "sources": sources}))
}

pub fn stats_csv(report: &Value) -> String {
    let cell = |value: &Value| {
        let text = match value {
            Value::Null => String::new(),
            Value::String(text) => text.clone(),
            Value::Array(items) => items.iter().filter_map(Value::as_str).collect::<Vec<_>>().join(";"),
            other => other.to_string(),
        };
        if text.contains([',', '"', '\n', '\r']) { format!("\"{}\"", text.replace('"', "\"\"")) } else { text }
    };
    let (before, last) = COLUMNS.split_at(8);
    let mut out = [before, &FIELDS, last].concat().join(",") + "\n";
    for item in report["sessions"].as_array().into_iter().flatten() {
        let cells: Vec<String> = before.iter().map(|name| cell(&item[*name]))
            .chain(FIELDS.iter().map(|name| cell(&item["tokens"][*name])))
            .chain(last.iter().map(|name| cell(&item[*name]))).collect();
        out += &(cells.join(",") + "\n");
    }
    out
}
