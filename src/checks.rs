//! Project gate with reusable results, and the minimum risk level of a change.
use crate::git::{ask, names, Git};
use crate::json::{dumps, is_one, loads, truthy, Style};
use crate::log::{still_there, Log, Recorder};
use crate::sys::{at, conflict, decode_name, encode_name, env, native, now, os_error, realpath, replace, shown, stamp, stat, Fail, Res};
use regex::{Regex, RegexBuilder};
use serde_json::{json, Map, Value};
use sha2::{Digest, Sha256};
use std::io::{IsTerminal, Read};
use std::path::Path;
use std::process::{Command, ExitStatus, Stdio};

/// Bounds changes in the machine that the inputs do not show.
const KEEP_SECONDS: f64 = 24.0 * 3600.0;
const KEEP_RECEIPTS: usize = 50;
pub const DEFAULT_IGNORE: [&str; 2] = ["pcdd/changes/**", "pcdd/reviews.md"];
const LEVELS: [&str; 2] = ["medium", "high"];

/// The texts of a list, or None when it holds anything else.
pub fn strings(value: Option<&Value>) -> Option<Vec<&str>> {
    match value {
        None => Some(Vec::new()),
        Some(value) => value.as_array()?.iter().map(|item| item.as_str().filter(|item| !item.is_empty())).collect(),
    }
}

/// Only * and ? are special; syntax that would never match is an error, not a silent miss.
fn globs(value: Option<&Value>) -> bool {
    strings(value).is_some_and(|items| !items.iter().any(|item| item.contains(['[', ']', '{', '}']) || item.trim_start().starts_with('!')))
}

/// A section of the settings: its keys have to be known.
fn section<'a>(config: &'a Value, name: &str, keys: &[&str]) -> Option<Vec<(&'a String, &'a Value)>> {
    match config.get(name) {
        None => Some(Vec::new()),
        Some(value) => value.as_object().filter(|items| items.keys().all(|key| keys.contains(&key.as_str()))).map(|items| items.iter().collect()),
    }
}

fn valid_tests(value: &Value) -> bool {
    let within = |name: &str, whole: bool| value.get(name).is_none_or(|number| {
        (!whole || number.is_i64() || number.is_u64()) && number.as_f64().is_some_and(|number| (0.0..=1e6).contains(&number))
    });
    value.as_object().is_some_and(|items| items.keys().all(|key| ["files", "max_ratio", "free_lines"].contains(&key.as_str())))
        && value.get("files").is_some_and(truthy) && globs(value.get("files")) && within("max_ratio", false) && within("free_lines", true)
}

/// The model that the project chose for the reviewer of medium-risk changes in Claude Code.
pub fn reviewer_model(config: &Value) -> Option<&str> {
    config["models"]["claude"]["review_medium"].as_str()
}

/// It goes into the header of an agent file, so only what a model name uses is accepted.
pub fn valid_models(config: &Value) -> bool {
    let name = |value: &Value| value.as_str().is_some_and(|name| {
        name.len() <= 200 && name.starts_with(|first: char| first.is_ascii_alphanumeric()) && !name.ends_with(':')
            && name.chars().all(|item| item.is_ascii_alphanumeric() || "._:/@-[]".contains(item))
    });
    section(config, "models", &["claude"]).is_some_and(|agents| agents.iter().all(|(agent, roles)| {
        roles.is_object() && section(&config["models"], agent, &["review_medium"]).is_some_and(|roles| roles.iter().all(|(_, value)| name(value)))
    }))
}

pub fn valid_settings(config: &Value) -> bool {
    let inputs = section(config, "gate_inputs", &["files", "env", "commands"]);
    let risk = section(config, "risk", &LEVELS);
    is_one(config.get("schema")) && config.get("gate").is_some() && strings(config.get("gate")).is_some()
        && strings(config.get("database_gate")).is_some() && globs(config.get("gate_ignore"))
        && inputs.is_some_and(|inputs| inputs.iter().all(|(name, value)| {
            strings(Some(value)).is_some_and(|items| *name != "files" || !items.iter().any(|item| item.contains(['*', '?'])))
        }))
        && risk.is_some_and(|risk| risk.iter().all(|(_, value)| globs(Some(value))))
        && config.get("tests").is_none_or(valid_tests) && valid_models(config)
}

/// Project-relative patterns: * stays inside a folder, ** crosses folders, a bare path also covers
/// everything under it.
pub struct Matcher(Option<Regex>);

impl Matcher {
    pub fn new<'a>(patterns: impl IntoIterator<Item = &'a str>, ignore_case: bool) -> Matcher {
        let tokens = Regex::new(r"\*\*/|\*\*|\*|\?|[^*?]+").expect("a valid pattern");
        let parts: Vec<String> = patterns.into_iter().map(|pattern| {
            let pattern = pattern.trim().split('/').filter(|part| !matches!(*part, "" | ".")).collect::<Vec<_>>().join("/");
            let body: String = tokens.find_iter(&pattern).map(|token| match token.as_str() {
                "**/" => "(?:.*/)?".to_owned(),
                "**" => ".*".to_owned(),
                "*" => "[^/]*".to_owned(),
                "?" => "[^/]".to_owned(),
                text => regex::escape(text),
            }).collect();
            if body.is_empty() { ".*".to_owned() } else { body + "(?:/.*)?" }
        }).collect();
        Matcher((!parts.is_empty()).then(|| {
            RegexBuilder::new(&format!(r"\A(?:{})\z", parts.join("|"))).dot_matches_new_line(true).case_insensitive(ignore_case)
                .size_limit(1 << 30).build().expect("the patterns are escaped")
        }))
    }

    pub fn matches(&self, name: &str) -> bool {
        self.0.as_ref().is_some_and(|pattern| pattern.is_match(name))
    }
}

#[cfg(unix)]
fn executable(_: &Path, found: &std::fs::Metadata) -> bool {
    std::os::unix::fs::PermissionsExt::mode(&found.permissions()) & 0o111 != 0
}

#[cfg(not(unix))]
fn executable(path: &Path, _: &std::fs::Metadata) -> bool {
    path.extension().is_some_and(|kind| ["exe", "bat", "cmd", "com"].iter().any(|other| kind.eq_ignore_ascii_case(other)))
}

/// Type, executable bit and content, also of what a link points to; None for what cannot be
/// identified by content. A link to a folder is covered by its files only if Git lists them.
pub fn file_state(path: &Path, top: &Path) -> Res<Option<Vec<u8>>> {
    let Some(found) = stat(path, false)? else {
        return Ok(Some(b"absent".to_vec()));
    };
    if found.file_type().is_symlink() {
        return Ok(link_state(path, top).unwrap_or(None));
    }
    if !found.is_file() {
        return Ok(None);
    }
    let mut file = at(std::fs::File::open(path), path)?;
    let (mut content, mut block) = (Sha256::new(), vec![0; 1 << 16]);
    loop {
        match at(file.read(&mut block), path)? {
            0 => break,
            size => content.update(&block[..size]),
        }
    }
    let mut state = if executable(path, &found) { b"exec ".to_vec() } else { b"file ".to_vec() };
    state.extend(content.finalize().iter());
    Ok(Some(state))
}

fn link_state(path: &Path, top: &Path) -> Res<Option<Vec<u8>>> {
    let target = realpath(path);
    let state = if stat(&target, true)?.is_some_and(|found| found.is_dir()) {
        let listed = target != top && target.starts_with(top) && ask(top, &["check-ignore", "-q", &shown(&target)]).is_none();
        listed.then(|| b"folder".to_vec())
    } else if crate::sys::is_link(&target)? {
        Some(b"loop".to_vec())
    } else {
        file_state(&target, top)?
    };
    let written = at(std::fs::read_link(path), path)?;
    Ok(state.map(|state| [b"link ", encode_name(&shown(&written)).as_slice(), b" ", &state].concat()))
}

/// A command as the person wrote it, for the shell of the system.
fn shell(command: &str, folder: &Path) -> Command {
    #[cfg(windows)]
    let mut process = {
        use std::os::windows::process::CommandExt;
        let mut process = Command::new(env("COMSPEC").unwrap_or("cmd.exe".into()));
        process.raw_arg(format!("/c \"{command}\""));
        process
    };
    #[cfg(not(windows))]
    let mut process = {
        let mut process = Command::new("/bin/sh");
        process.arg("-c").arg(native(command));
        process
    };
    process.current_dir(folder);
    process
}

fn exit_code(status: ExitStatus) -> i32 {
    #[cfg(unix)]
    if let Some(signal) = std::os::unix::process::ExitStatusExt::signal(&status) {
        return -signal;
    }
    status.code().unwrap_or(1)
}

/// Identifies everything the gate declares or Git shows; None when that is not possible.
fn fingerprint(git: &Git, config: &Value) -> Res<Option<String>> {
    let Some(layout) = &git.layout else {
        return Ok(None);
    };
    let top = &layout.top;
    let Some(listed) = ask(top, &["ls-files", "-z", "--cached", "--others", "--exclude-standard"]) else {
        return Ok(None);
    };
    let inside = realpath(&git.root).strip_prefix(top).map(shown).unwrap_or_default().replace(std::path::MAIN_SEPARATOR, "/");
    let prefix = if inside.is_empty() { inside } else { inside + "/" };
    let patterns: Vec<String> = ignored(config).iter().map(|pattern| format!("{prefix}{pattern}")).collect();
    let ignored = Matcher::new(patterns.iter().map(String::as_str), false);
    let mut total = Sha256::new();
    let mut add = |value: &[u8]| {
        total.update(format!("{}:", value.len()).as_bytes());
        total.update(value);
    };
    // Another worktree has its own installed dependencies.
    for value in [crate::project::VERSION, std::env::consts::OS, std::env::consts::ARCH, &dumps(&config["gate"], Style::Spaced, true),
                  &shown(top), &prefix] {
        add(&encode_name(value));
    }
    for name in names(&listed) {
        if ignored.matches(&name) {
            continue;
        }
        let Some(state) = file_state(&top.join(native(&name)), top)? else {
            return Ok(None); // A submodule or nested repository.
        };
        add(&encode_name(&name));
        add(&state);
    }
    let inputs = |name: &str| strings(config["gate_inputs"].get(name)).unwrap_or_default();
    for name in inputs("files") {
        let Some(state) = file_state(&git.root.join(native(name)), top)? else {
            return Ok(None);
        };
        add(b"file");
        add(&encode_name(name));
        add(&state);
    }
    for name in inputs("env") {
        add(b"env");
        add(&encode_name(name));
        add(&env(name).map_or(b"unset".to_vec(), |value| encode_name(&format!("set {value}"))));
    }
    for command in inputs("commands") {
        let output = shell(command, &git.root).stdin(Stdio::inherit()).output().map_err(|error| os_error(&error, None))?;
        if !output.status.success() {
            return conflict(format!("Gate input command failed: {command}"));
        }
        for value in [b"command", command.as_bytes(), &output.stdout, &output.stderr] {
            add(value);
        }
    }
    Ok(Some(crate::sys::hex(&total.finalize())))
}

fn ignored(config: &Value) -> Vec<&str> {
    match config.get("gate_ignore") {
        None => DEFAULT_IGNORE.to_vec(),
        ignored => strings(ignored).unwrap_or_default(),
    }
}

/// Valid, recent results. Anything unreadable only means running the gate again.
fn load_receipts(path: &Path) -> Map<String, Value> {
    let data = std::fs::read(path).ok().and_then(|data| loads(&data).ok());
    let Some(Value::Object(mut data)) = data else {
        return Map::new();
    };
    if data.values().any(|receipt| receipt["passed_at"].as_f64().is_none()) {
        return Map::new();
    }
    let now = now();
    data.retain(|_, receipt| {
        let age = now - receipt["passed_at"].as_f64().unwrap_or(0.0);
        (0.0..KEEP_SECONDS).contains(&age) && receipt.get("head").is_some()
    });
    data
}

fn save_receipt(path: &Path, key: &str, commit: Option<&str>) -> Res<()> {
    let mut data = load_receipts(path);
    data.insert(key.to_owned(), json!({"passed_at": now(), "head": commit}));
    let mut items: Vec<(String, Value)> = data.into_iter().collect();
    items.sort_by(|a, b| a.1["passed_at"].as_f64().partial_cmp(&b.1["passed_at"].as_f64()).expect("they are numbers"));
    let extra = items.len().saturating_sub(KEEP_RECEIPTS);
    let data = Value::Object(items.into_iter().skip(extra).collect());
    replace(path, ".pcdd-gate-", dumps(&data, Style::Spaced, true).as_bytes(), false)
}

/// A gate by differences tests less from a later commit, so a result is valid only from the commit
/// where it ran or its descendants.
fn covers(git: &Git, receipt: &Value, current: Option<&str>) -> bool {
    match &receipt["head"] {
        Value::Null => true,
        Value::String(commit) => Some(commit.as_str()) == current || git.descends(commit),
        _ => false,
    }
}

pub struct Options<'a> {
    pub database: bool,
    pub force: bool,
    pub machine: bool,
    /// Says where the output is going, before anything runs.
    pub announce: &'a dyn Fn(&str),
}

pub fn run_gate(git: &Git, config: &Value, options: &Options) -> Res<Value> {
    if env("PCDD_GATE").is_some_and(|value| !value.is_empty()) {
        return conflict("The gate cannot run inside itself; remove pcdd gate from its commands");
    }
    let commands = strings(config.get(if options.database { "database_gate" } else { "gate" })).unwrap_or_default();
    if commands.is_empty() {
        return conflict("No gate commands configured");
    }
    let limited = config.get("tests").is_some();
    // What was measured, and whether it stops the gate. A database gate does not measure.
    let measure = || -> Res<(Value, bool)> {
        let found = crate::budget::budget_state(git, config)?;
        let over = found["state"] == "over";
        Ok((if found["state"] == "none" { Value::Null } else { found }, over))
    };
    let refused = |tests: Value| Ok(json!({"result": "failed", "saved": false, "reason": "tests", "commands": [], "output": null,
                                           "log": null, "tests": tests}));
    let with = |mut report: Value, tests: &Value| {
        if !tests.is_null() {
            report["tests"] = tests.clone();
        }
        report
    };
    let mut tests = Value::Null;
    // Before a saved result: the limit depends on the last commit, not only on the content that passed.
    if !options.database && limited {
        let (found, over) = measure()?;
        if over {
            return refused(found);
        }
        tests = found;
    }
    // A database's state cannot be identified, so its checks always run.
    let key = if options.database { None } else { fingerprint(git, config)? };
    let receipts = git.layout.as_ref().map(|layout| layout.common_dir.join("pcdd-gate.json"));
    let commit = git.head();
    if let (Some(key), Some(path), false) = (&key, &receipts, options.force) {
        if let Some(receipt) = load_receipts(path).get(key) {
            // A later commit may have set a limit that this change removes; on the same one it was measured
            // then, and only an exception is left to say.
            let excepted = || crate::budget::exception_path(git).is_some_and(|path| path.exists());
            if !limited && (receipt["head"].as_str() != commit.as_deref() || excepted()) {
                let (found, over) = measure()?;
                if over {
                    return refused(found);
                }
                tests = found;
            }
            if covers(git, receipt, commit.as_deref()) {
                let when = stamp(receipt["passed_at"].as_f64().unwrap_or(0.0));
                return Ok(with(json!({"result": "reused", "passed_at": when, "commands": []}), &tests));
            }
        }
    }
    // A limit that only the last commit has: this change removes it.
    if !options.database && !limited {
        let (found, over) = measure()?;
        if over {
            return refused(found);
        }
        tests = found;
    }
    // A person at a terminal watches it run, and a CI job keeps its own log. Anyone else, such as an
    // agent, reads all that is printed: it gets the end of a failure, and the rest stays in a file.
    let live = env("CI").is_some_and(|value| !value.is_empty()) || (!options.machine && std::io::stdout().is_terminal());
    let log = if live { None } else { Log::open(git) };
    let ran = run_commands(git, &commands, options, log)?;
    let mut report = json!({"result": if ran.failed { "failed" } else { "passed" }, "saved": false, "reason": null,
                            "commands": ran.commands, "output": ran.output, "log": ran.log});
    report = with(report, &tests);
    if ran.failed {
        return Ok(report);
    }
    report["reason"] = match (&key, &receipts) {
        _ if options.database => json!("database"),
        (Some(key), Some(path)) => {
            if fingerprint(git, config)?.as_ref() != Some(key) || git.head() != commit {
                json!("inputs_changed")
            } else if save_receipt(path, key, commit.as_deref()).is_err() {
                json!("not_writable") // For example, a sandbox where the Git folder is read-only.
            } else {
                report["saved"] = json!(true);
                Value::Null
            }
        }
        _ => json!("not_identifiable"),
    };
    Ok(report)
}

struct Ran {
    failed: bool,
    commands: Vec<Value>,
    output: Option<String>,
    log: Option<String>,
}

fn run_commands(git: &Git, commands: &[&str], options: &Options, log: Option<(std::fs::File, Log)>) -> Res<Ran> {
    let mut ran = Ran { failed: false, commands: Vec::new(), output: None, log: None };
    let (mut recorder, log) = match log {
        Some((file, log)) => {
            (options.announce)(&shown(&log.path));
            let same = at(file.try_clone(), &log.path)?;
            (Some(Recorder::new(file).map_err(|error| os_error(&error, None))?), Some((same, log)))
        }
        None => (None, None),
    };
    for command in commands {
        let started = std::time::Instant::now();
        let mut process = shell(command, &git.root);
        process.env("PCDD_GATE", "1");
        let status = match &mut recorder {
            Some(recorder) => recorder.run(command, process, exit_code),
            None => {
                if options.machine {
                    process.stdout(std::io::stderr());
                }
                process.status().map(exit_code)
            }
        };
        let code = status.map_err(|error| os_error(&error, None))?;
        let seconds = (started.elapsed().as_secs_f64() * 10.0).round() / 10.0;
        ran.commands.push(json!({"command": command, "exit_code": code, "seconds": seconds}));
        if code != 0 {
            ran.failed = true;
            break;
        }
    }
    if let (Some(mut recorder), Some((file, log))) = (recorder, log) {
        let (output, late) = recorder.drain();
        if ran.failed {
            ran.output = Some(crate::log::ending(&output, &late));
        }
        let there = still_there(&file, &log.path);
        drop(file);
        let whole = recorder.close();
        ran.log = log.settle(there && whole, ran.failed).map(|path| shown(&path));
    }
    Ok(ran)
}

/// Rules of a level, from the settings.
fn rules<'a>(config: &'a Value, level: &str) -> Vec<&'a str> {
    strings(config["risk"].get(level)).unwrap_or_default()
}

pub fn ignores_case(git: &Git) -> bool {
    git.run(&["config", "--type=bool", "core.ignorecase"]).is_some_and(|output| output.trim_ascii() == b"true")
}

pub fn risk_floor(git: &Git, config: &Value, base: Option<&str>) -> Res<Value> {
    if git.layout.is_none() {
        return conflict("The risk check needs a Git repository");
    }
    let mut start = git.head();
    if let Some(base) = base {
        let output = if base.starts_with('-') { None } else { git.run(&["merge-base", base, "HEAD"]) };
        match output.filter(|output| !output.is_empty()) {
            Some(output) => start = Some(decode_name(&output).trim().to_owned()),
            None => return conflict(format!("Unknown base commit: {base}")),
        }
    }
    let mut changed = git.list(&["ls-files", "-z", "--others", "--exclude-standard"])?;
    match &start {
        // Staged content can differ from the files on disk, and it is what a commit takes.
        Some(start) => {
            changed.extend(git.list(&["diff", "--name-only", "-z", "--no-renames", "--relative", "--ignore-submodules=none", start, "--"])?);
            changed.extend(git.list(&["diff", "--cached", "--name-only", "-z", "--no-renames", "--relative", "--ignore-submodules=none",
                                      start, "--"])?);
        }
        None => changed.extend(git.list(&["ls-files", "-z", "--cached"])?),
    }
    let ignore_case = ignores_case(git);
    let previous = start.and_then(|start| git.run(&["show", &format!("{start}:./.pcdd/config.json")])).filter(|data| !data.is_empty());
    let old = previous.as_ref().and_then(|data| loads(data).ok()).filter(valid_settings).unwrap_or(Value::Null);
    let mut matches = Map::new();
    let (mut configured, mut found) = (false, "low");
    for level in LEVELS {
        // The rules of the base also apply: a change cannot lower its own floor.
        let patterns = [rules(config, level), rules(&old, level)].concat();
        configured |= !patterns.is_empty();
        let matcher = Matcher::new(patterns, ignore_case);
        let hits: Vec<&String> = changed.iter().filter(|name| matcher.matches(name)).collect();
        if !hits.is_empty() {
            found = level;
        }
        matches.insert(level.to_owned(), json!(hits));
    }
    let declared = |config: &Value| config.get("risk").cloned().unwrap_or_else(|| json!({}));
    Ok(json!({"level": configured.then_some(found), "matches": matches, "changed": changed.len(),
              "rules_changed": previous.is_some() && declared(&old) != declared(config)}))
}

/// Whether a review is still owed. Without declared zones the level is the agent's to set, so the CLI
/// cannot say. Nor when nothing is uncommitted: what is already committed cannot be compared.
pub fn review_due(level: &Value, state: &Value) -> Value {
    if !truthy(level) || state == "clean" { Value::Null } else { json!(level != "low" && state != "passed") }
}

/// The settings of the project, once they are known to be valid.
pub fn settings(project: &crate::project::Project) -> Res<Value> {
    project.pending()?;
    project.installation()?;
    match project.load(".pcdd/config.json")? {
        Some(config) if valid_settings(&config) => Ok(config),
        _ => Err(Fail::Conflict("Invalid project configuration".into())),
    }
}
