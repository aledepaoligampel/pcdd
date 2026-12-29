//! What a person or a program reads. Reports as JSON do not depend on the language.
use crate::json::{dumps, loads, Style};
use crate::sys::{as_raw_byte, at, env, invalid, is_link, replace, shown, stat, Fail, Res};
use serde_json::{json, Value};
use std::io::{self, IsTerminal, Write};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

fn preference_path() -> PathBuf {
    let base = env("XDG_CONFIG_HOME").map(|base| PathBuf::from(crate::sys::native(&base))).filter(|base| base.is_absolute());
    base.unwrap_or_else(|| std::env::home_dir().unwrap_or_default().join(".config")).join("pcdd").join("preferences.json")
}

fn safe_preference_path() -> Res<PathBuf> {
    let path = preference_path();
    if is_link(&path)? || is_link(path.parent().expect("it has a folder"))? {
        return invalid("Unsafe preference path");
    }
    Ok(path)
}

fn preferences() -> Res<Value> {
    let path = safe_preference_path()?;
    if stat(&path, true)?.is_none() {
        return Ok(json!({}));
    }
    let data = loads(&at(std::fs::read(&path), &path)?)?;
    let known = data.as_object().is_some_and(|data| {
        data.get("language").is_none_or(|value| matches!(value.as_str(), Some("es" | "en" | "auto")))
    });
    if known { Ok(data) } else { invalid("Invalid language preference") }
}

pub fn save_language(language: &str) -> Res<()> {
    let path = safe_preference_path()?;
    let folder = path.parent().expect("it has a folder");
    at(std::fs::create_dir_all(folder), folder)?;
    let lock = path.with_extension("lock");
    at(std::fs::OpenOptions::new().write(true).create_new(true).open(&lock), &lock)?;
    let result = preferences().and_then(|mut data| {
        data["language"] = json!(language);
        let text = dumps(&data, Style::Indented, true) + "\n";
        replace(&path, ".preferences-", text.as_bytes(), true)
    });
    let _ = std::fs::remove_file(&lock);
    result
}

fn supported(code: &str) -> String {
    if code == "en" { "en" } else { "es" }.to_owned()
}

/// The first of these variables that is not empty.
fn locale(names: [&str; 3]) -> String {
    names.iter().filter_map(|name| env(name)).find(|value| !value.is_empty()).unwrap_or_default().trim().to_lowercase()
}

/// Asking the system takes longer than most commands, so it is only done when the language will show.
pub fn detect_language(explicit: Option<&str>, shown: bool) -> Res<String> {
    if let Some(explicit) = explicit.filter(|explicit| !explicit.is_empty()) {
        return Ok(supported(explicit));
    }
    let saved = preferences()?;
    if let Some(saved @ ("es" | "en")) = saved.get("language").and_then(Value::as_str) {
        return Ok(saved.to_owned());
    }
    // The first locale that is set owns the choice. C and POSIX carry no language of the user, so
    // macOS can give its preference instead.
    let selected = locale(["LC_ALL", "LC_MESSAGES", "LANG"]);
    let code = selected.split(['-', '_', '.', '@']).next().unwrap_or_default();
    if !matches!(code, "" | "c" | "posix") {
        return Ok(supported(code));
    }
    let system = if shown { system_language() } else { None };
    Ok(system.map_or("es".to_owned(), |code| supported(&code)))
}

#[cfg(target_os = "macos")]
fn system_language() -> Option<String> {
    let (send, answer) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let asked = std::process::Command::new("/usr/bin/defaults").args(["read", "-g", "AppleLanguages"]).output();
        let _ = send.send(asked);
    });
    let output = answer.recv_timeout(Duration::from_secs(1)).ok()?.ok().filter(|output| output.status.success())?;
    // The first language of a list such as ("es-AR", "en-US").
    let text = String::from_utf8_lossy(&output.stdout).into_owned();
    text.split(|letter: char| letter.is_whitespace() || "(\",".contains(letter))
        .map(|word| word.split(['-', '_']).next().unwrap_or_default())
        .find(|code| matches!(code.len(), 2 | 3) && code.bytes().all(|byte| byte.is_ascii_lowercase())).map(str::to_owned)
}

#[cfg(not(target_os = "macos"))]
fn system_language() -> Option<String> {
    None
}

/// False when the locale names a character set other than UTF-8.
fn unicode_output() -> bool {
    let selected = locale(["LC_ALL", "LC_CTYPE", "LANG"]);
    match selected.split('@').next().unwrap_or_default().split_once('.') {
        Some((_, charset)) => matches!(charset, "utf-8" | "utf8"),
        None => true,
    }
}

pub struct Ui {
    pub language: String,
    pub machine: bool,
    messages: Value,
    unicode: bool,
}

impl Ui {
    pub fn new(language: &str, machine: bool) -> Ui {
        let messages = match language {
            "en" => include_str!("pcdd_toolkit/locales/en.json"),
            _ => include_str!("pcdd_toolkit/locales/es.json"),
        };
        Ui {
            language: language.to_owned(),
            machine,
            messages: serde_json::from_str(messages).expect("the messages are valid"),
            unicode: unicode_output(),
        }
    }

    /// A message with its {names} replaced.
    pub fn text(&self, key: &str, values: &Value) -> String {
        let (mut out, mut rest) = (String::new(), self.messages[key].as_str().unwrap_or(key));
        while let Some((before, after)) = rest.split_once('{') {
            let Some((name, after)) = after.split_once('}') else { break };
            out += before;
            match &values[name] {
                Value::String(value) => out += value,
                value => out += &value.to_string(),
            }
            rest = after;
        }
        out + rest
    }

    fn plain(&self, key: &str) -> String {
        self.text(key, &Value::Null)
    }

    /// Keeps terminals that are not UTF-8 usable, including paths and accents.
    fn printable(&self, text: &str) -> String {
        text.chars().map(|character| {
            if as_raw_byte(character).is_some() || !(self.unicode || character.is_ascii()) { '?' } else { character }
        }).collect()
    }

    fn print(&self, text: &str) {
        self.raw(&(self.printable(text) + "\n"));
    }

    pub fn raw(&self, text: &str) {
        let mut out = io::stdout().lock();
        if out.write_all(text.as_bytes()).and_then(|()| out.flush()).is_err() {
            std::process::exit(1); // Nobody reads it.
        }
    }

    pub fn warn(&self, text: &str) {
        let _ = io::stderr().lock().write_all(self.printable(text).as_bytes());
    }

    pub fn announce_log(&self, path: &str) {
        self.warn(&(self.text("gate_running", &json!({"path": path})) + "\n"));
    }

    fn json(&self, value: &Value) {
        self.raw(&(dumps(value, Style::Compact, true) + "\n"));
    }

    pub fn version(&self) {
        let version = env!("CARGO_PKG_VERSION");
        if self.machine { self.json(&json!({"version": version})) } else { self.raw(&format!("{version}\n")) }
    }

    pub fn help(&self, text: &str) {
        if self.machine { self.json(&json!({"help": text})) } else { self.raw(&self.printable(text)) }
    }

    fn paint(&self, text: &str, tone: &str, terminal: bool) -> String {
        let no_terminal = matches!(env("TERM").as_deref(), None | Some("" | "dumb"));
        if self.machine || !terminal || env("NO_COLOR").is_some() || no_terminal {
            return text.to_owned();
        }
        let code = match tone {
            "brand" => "1;36",
            "success" => "32",
            "warning" => "33",
            "error" => "31",
            _ => "2",
        };
        format!("\x1b[{code}m{text}\x1b[0m")
    }

    fn styled(&self, text: &str, tone: &str) -> String {
        self.paint(text, tone, io::stdout().is_terminal())
    }

    fn say(&self, key: &str, values: &Value, tone: &str) {
        self.print(&self.styled(&self.text(key, values), tone));
    }

    pub fn logo(&self) {
        if self.machine {
            return;
        }
        let symbol = if self.unicode { "›_" } else { ">_" };
        self.print(&format!("\n  {}\n  Progressive Change-Driven Development\n  {}\n",
                            self.styled(&format!("{symbol} pcdd"), "brand"), self.styled(&self.plain("tagline"), "secondary")));
    }

    /// Runs a step, with an animation when a person is watching.
    pub fn step<T>(&self, command: &str, work: impl FnOnce() -> T) -> T {
        let watched = !self.machine && io::stdout().is_terminal() && io::stderr().is_terminal()
            && env("TERM").as_deref() != Some("dumb") && env("NO_COLOR").is_none();
        if !watched {
            return work();
        }
        let message = self.plain(&format!("working_{command}"));
        let stopped = AtomicBool::new(false);
        let (drawn, first) = std::sync::mpsc::channel();
        let result = std::thread::scope(|scope| {
            let worker = scope.spawn(|| {
                let drawn = drawn;
                for frame in "|/-\\".chars().cycle() {
                    self.warn(&format!("\r  {frame} {message}"));
                    let _ = drawn.send(());
                    std::thread::park_timeout(Duration::from_millis(80));
                    if stopped.load(Ordering::SeqCst) {
                        break;
                    }
                }
            });
            let _ = first.recv();
            let result = work();
            stopped.store(true, Ordering::SeqCst);
            worker.thread().unpark();
            let _ = worker.join();
            result
        });
        self.warn(&format!("\r{}\r", " ".repeat(message.chars().count() + 5)));
        result
    }

    pub fn error(&self, error: &Fail, code: &str) {
        let message = error.message();
        if self.machine {
            self.json(&json!({"error": {"code": code, "message": message}}));
            return;
        }
        let text = self.translated(&message).unwrap_or_else(|| {
            let path = if let Fail::Os { path: Some(path), .. } = error { format!(" {path}") } else { String::new() };
            self.plain("unexpected") + &path
        });
        self.warn(&(self.paint(&format!("PCDD: {text}"), "error", io::stderr().is_terminal()) + "\n"));
        self.warn(&(self.plain("error_hint") + "\n"));
    }

    fn translated(&self, message: &str) -> Option<String> {
        let known = self.messages["errors"].as_object()?;
        let (prefix, text) = known.iter().filter(|(prefix, _)| message.starts_with(prefix.as_str()))
            .max_by_key(|(prefix, _)| prefix.chars().count())?;
        Some(text.as_str()?.to_owned() + &message[prefix.len()..])
    }

    pub fn result(&self, command: &str, data: &Value) {
        if self.machine {
            self.json(data);
            return;
        }
        match command {
            "init" | "update" => self.installed(data),
            "doctor" => {
                self.say("healthy", &json!({"version": data["installed"]}), "success");
                if let Some(model) = data["models"]["claude"]["review_medium"].as_str() {
                    self.say("models_review", &json!({"model": model}), "secondary");
                }
                for warning in texts(&data["warnings"]) {
                    let key = match warning {
                        _ if warning.starts_with("Living specs") => "specs_warning",
                        _ if warning.starts_with("The model") => "models_warning",
                        _ => "gate_warning",
                    };
                    self.say(key, data, "warning");
                }
            }
            "rollback" | "recover" => self.say("restored", data, "success"),
            "new" => self.print(&self.text("change_created", data)),
            "language" => self.print(&self.text(if data["saved"] == true { "language_saved" } else { "language_current" }, data)),
            "gate" => self.gate(data),
            "risk" => {
                self.risk(data);
                self.review(&data["review"], data["review_due"].as_bool(), !data["level"].is_null());
            }
            "review" => self.review(data, None, true),
            "tests" => self.tests(data),
            "specs" => self.specs(data),
            "stats" => self.stats(data),
            _ if data.get("changes").is_some() => self.overview(data),
            _ => {
                self.print(&self.text("progress", &json!({"done": data["completed"], "total": data["total"]})));
                self.print(&self.plain("acceptance"));
            }
        }
    }

    fn installed(&self, data: &Value) {
        let dry = data["dry_run"] == true;
        if dry { self.say("preview", data, "warning") } else { self.say("ready", data, "success") }
        if list(&data["files"]).is_empty() {
            self.say("unchanged", data, "secondary");
        }
        for (action, tone) in [("create", "success"), ("update", "warning"), ("remove", "warning"), ("preserve", "secondary")] {
            for path in texts(&data["actions"][action]) {
                self.print(&format!("  {}  {path}", self.styled(&self.plain(action), tone)));
            }
        }
        self.print(&format!("\n{}", self.styled(&self.plain("preserved"), "secondary")));
        self.print(&self.plain(if dry { "apply" } else { "next" }));
    }

    fn tests(&self, data: &Value) {
        let state = text(&data["state"]);
        let tone = match state {
            "within" => "success",
            "over" => "error",
            "allowed" => "warning",
            _ => return self.say("tests_none", data, "secondary"),
        };
        let values = json!({"tests": data["test_lines"], "code": data["code_lines"], "limit": data["limit"], "note": data["note"]});
        self.say(&format!("tests_{state}"), &values, tone);
        if state != "within" {
            for item in list(&data["files"]) {
                self.print(&format!("  +{}  {}", item["lines"], text(&item["path"])));
            }
        }
        if state == "over" {
            self.print(&self.plain("tests_hint"));
        }
    }

    fn gate(&self, data: &Value) {
        if data["tests"].is_object() && data["tests"]["state"] != "within" {
            self.tests(&data["tests"]);
        }
        match data["result"].as_str() {
            Some("failed") if data["reason"] == "tests" => self.say("gate_tests", data, "error"),
            Some("reused") => self.say("gate_reused", &json!({"when": data["passed_at"]}), "success"),
            Some("failed") => {
                let last = list(&data["commands"]).last().cloned().unwrap_or_default();
                if let Some(output) = data["output"].as_str().filter(|output| !output.is_empty()) {
                    self.print(output.trim_end_matches('\n'));
                }
                self.say("gate_failed", &json!({"command": last["command"], "code": last["exit_code"]}), "error");
            }
            _ => {
                self.say("gate_passed", data, "success");
                if let Some(reason) = data["reason"].as_str() {
                    self.say(&format!("gate_{reason}"), data, "secondary");
                }
            }
        }
        if data["log"].is_string() {
            self.say("gate_log", &json!({"path": data["log"]}), "secondary");
        }
    }

    fn risk(&self, data: &Value) {
        let Some(level) = data["level"].as_str() else {
            self.say("risk_none", data, "secondary");
            return;
        };
        let tone = match level {
            "low" => "success",
            "medium" => "warning",
            _ => "error",
        };
        self.say("risk_level", &json!({"level": self.plain(&format!("level_{level}"))}), tone);
        for path in texts(&data["matches"][level]) {
            self.print(&format!("  {path}"));
        }
        if data["rules_changed"] == true {
            self.say("risk_rules_changed", data, "warning");
        }
    }

    fn review(&self, data: &Value, due: Option<bool>, zones: bool) {
        let state = data["state"].as_str().unwrap_or_default();
        let tone = match state {
            "passed" => "success",
            "stale" => "error",
            "none" if due != Some(false) => "warning",
            _ => "secondary",
        };
        self.say(&format!("review_{state}"), &json!({"files": data["files"], "when": data["reviewed_at"]}), tone);
        for name in texts(&data["stale"]) {
            self.print(&format!("  {name}"));
        }
        let unidentified = texts(&data["unidentified"]);
        if !unidentified.is_empty() {
            self.say("review_unidentified", &json!({"names": unidentified.join(", ")}), "secondary");
        }
        if due == Some(true) {
            self.say("review_due", data, "warning");
        } else if !zones {
            self.say("review_no_zones", data, "secondary");
        } else if due == Some(false) && state != "passed" {
            self.say("review_not_due", data, "secondary");
        }
    }

    fn specs(&self, data: &Value) {
        let modules = list(&data["specs"]);
        if modules.is_empty() {
            self.say("specs_none", data, "secondary");
        }
        let width = modules.iter().map(|item| text(&item["module"]).len()).max().unwrap_or(0);
        for item in modules {
            self.print(&format!("  {:width$}  {}", text(&item["module"]), self.text("specs_module", item)));
        }
        for (group, kind, tone) in [("problems", "problem", "error"), ("warnings", "warning", "warning")] {
            for item in list(&data[group]) {
                self.say(&format!("specs_{}", text(&item[kind])), item, tone);
            }
        }
        self.skipped("specs_skipped", data);
    }

    fn skipped(&self, key: &str, data: &Value) {
        let names = texts(&data["skipped"]);
        if !names.is_empty() {
            self.say(key, &json!({"names": names.join(", ")}), "warning");
        }
    }

    fn stats(&self, data: &Value) {
        let count = |value: &Value| match value.as_u64() {
            None => self.plain("stats_unknown"),
            Some(value) => {
                let digits = value.to_string();
                let groups: Vec<&str> = digits.as_bytes().rchunks(3).rev()
                    .map(|part| std::str::from_utf8(part).expect("digits")).collect();
                groups.join(&self.plain("thousands"))
            }
        };
        let sessions = !list(&data["sessions"]).is_empty();
        if !sessions {
            self.say("stats_none", data, "secondary");
        }
        for total in list(&data["totals"]) {
            let mut values = json!({"sessions": total["sessions"]});
            for (field, value) in total["tokens"].as_object().into_iter().flatten() {
                values[field] = json!(count(value));
            }
            self.print(&format!("  {}  {}", self.styled(text(&total["client"]), "brand"), self.text("stats_total", &values)));
            if total["without_usage"] != 0 {
                let missing = self.text("stats_without_usage", &json!({"count": total["without_usage"]}));
                self.print(&format!("  {}", self.styled(&missing, "warning")));
            }
        }
        for source in list(&data["sources"]) {
            if source["status"] != "read" {
                self.say(&format!("stats_{}", text(&source["status"])), source, "secondary");
            }
        }
        if sessions {
            self.say("stats_hint", data, "secondary");
        }
    }

    fn overview(&self, data: &Value) {
        let changes = list(&data["changes"]);
        if changes.is_empty() {
            self.say("status_none", data, "secondary");
        } else {
            let [full, empty, opening, closing, active, blocked] =
                if self.unicode { ["▰", "▱", "", "", "◐", "✕"] } else { ["#", "-", "[", "]", ">", "!"] };
            self.say("status_active", data, "brand");
            let width = changes.iter().map(|item| text(&item["change"]).len()).max().unwrap_or(0);
            for item in changes {
                let (done, total) = (item["completed"].as_u64().unwrap_or(0), item["total"].as_u64().unwrap_or(0));
                let filled = if total > 0 { (done as f64 * 10.0 / total as f64 + 0.5) as usize } else { 0 };
                let bar = format!("{opening}{}{}{closing}", full.repeat(filled), empty.repeat(10 - filled));
                let mut line = format!("  {:width$}  {} {done}/{total}", text(&item["change"]), self.styled(&bar, "brand"));
                for (group, mark, tone) in [("active", active, "success"), ("blocked", blocked, "error")] {
                    for task in texts(&item[group]) {
                        line += &format!("  {}", self.styled(&format!("{mark} {task}"), tone));
                    }
                }
                self.print(&line);
            }
        }
        let unreviewed: Vec<String> = list(&data["unreviewed"]).iter()
            .map(|item| format!("{} ({})", text(&item["change"]), text(&item["risk"]))).collect();
        if !unreviewed.is_empty() {
            self.say("status_unreviewed", &json!({"names": unreviewed.join(", ")}), "warning");
        }
        let reviews = texts(&data["reviews"]);
        if !reviews.is_empty() {
            self.say("status_reviews", data, "warning");
            for item in reviews {
                self.print(&format!("  {item}"));
            }
        }
        self.skipped("status_skipped", data);
        for item in list(&data["problems"]) {
            let problem = text(&item["problem"]);
            self.print(&format!("  {}: {}", text(&item["change"]), self.translated(problem).unwrap_or_else(|| problem.to_owned())));
        }
        if !list(&data["skipped"]).is_empty() {
            self.say("status_format", data, "secondary");
        }
    }
}

fn text(value: &Value) -> &str {
    value.as_str().unwrap_or_default()
}

fn list(value: &Value) -> &[Value] {
    value.as_array().map_or(&[], Vec::as_slice)
}

fn texts(value: &Value) -> Vec<&str> {
    list(value).iter().filter_map(Value::as_str).collect()
}

pub fn language_report(ui: &Ui, saved: Option<&str>) -> Value {
    json!({"language": saved.unwrap_or(&ui.language), "path": shown(&preference_path()), "saved": saved.is_some()})
}
