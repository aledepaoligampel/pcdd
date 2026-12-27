//! Review receipts: which content a review saw, so an edit after it does not pass as reviewed.
use crate::checks::{file_state, Matcher, DEFAULT_IGNORE};
use crate::git::{ask, Git, Layout};
use crate::json::{dumps, loads, Style};
use crate::sys::{at, conflict, decode_name, digest, hex, is_link, native, now, realpath, replace, shown, stamp, Res};
use serde_json::{json, Map, Value};
use std::collections::BTreeSet;
use std::path::Path;

const KEEP: usize = 50;

struct Snapshot {
    /// Commit it is compared with; None before the first one.
    head: Option<String>,
    /// State of every file that differs from HEAD, new and deleted ones included.
    files: Map<String, Value>,
    /// Those that cannot be identified by content.
    unidentified: Vec<String>,
    /// Those whose staged version is not the one on disk.
    mixed: Vec<String>,
}

fn layout(git: &Git) -> Res<&Layout> {
    match &git.layout {
        Some(layout) => Ok(layout),
        None => conflict("The review check needs a Git repository"),
    }
}

/// The documents of a change and the ledger are not the reviewed content.
fn snapshot(git: &Git) -> Res<Snapshot> {
    let top = &layout(git)?.top;
    let start = git.head();
    const DIFF: [&str; 5] = ["--name-only", "-z", "--no-renames", "--relative", "--ignore-submodules=none"];
    let diff = |before: &[&str], after: &[&str]| git.list(&[&["diff"], before, &DIFF, after, &["--"]].concat());
    let staged = match &start {
        Some(start) => diff(&["--cached"], &[start])?,
        None => git.list(&["ls-files", "-z", "--cached"])?,
    };
    let others = git.list(&["ls-files", "-z", "--others", "--exclude-standard"])?;
    let unstaged = diff(&[], &[])?;
    let mut listed: BTreeSet<&String> = staged.iter().chain(&others).chain(&unstaged).collect();
    let whole = match &start {
        Some(start) => diff(&[], &[start])?,
        None => BTreeSet::new(),
    };
    listed.extend(&whole);
    // The lock exists only while this very command runs.
    let ignored = Matcher::new(DEFAULT_IGNORE.into_iter().chain([".pcdd/lock"]), false);
    let (mut files, mut unidentified) = (Map::new(), Vec::new());
    for name in listed.into_iter().filter(|name| !ignored.matches(name)) {
        let (state, known) = state_of(git, top, name)?;
        files.insert(name.clone(), json!(state));
        if !known {
            unidentified.push(name.clone());
        }
    }
    // A commit takes the staged version: when it is not the one on disk, or the file was taken out of
    // the index, no review of the disk covers it.
    let mixed = staged.iter().filter(|name| (unstaged.contains(*name) || others.contains(*name)) && files.contains_key(*name)).cloned().collect();
    Ok(Snapshot { head: start, files, unidentified, mixed })
}

/// Content of a file as the receipt keeps it, and whether it could be read as content. A nested
/// repository or a link out of the project cannot, but Git commits what it points to, so that is what
/// the review saw.
fn state_of(git: &Git, top: &Path, name: &str) -> Res<(String, bool)> {
    let path = git.root.join(native(name));
    match file_state(&path, top)? {
        Some(state) => Ok((hex(&state), true)),
        None => Ok((reference(&path)?, false)),
    }
}

fn reference(path: &Path) -> Res<String> {
    if is_link(path)? {
        return Ok(format!("link {}", shown(&at(std::fs::read_link(path), path)?)));
    }
    let commit = if path.is_dir() { ask(path, &["rev-parse", "HEAD"]) } else { None };
    Ok(match commit.filter(|commit| !commit.is_empty()) {
        Some(commit) => {
            let dirty = ask(path, &["status", "--porcelain", "-z"]).unwrap_or_default();
            format!("repository {} {}", decode_name(&commit).trim(), digest(&dirty))
        }
        None => "other".into(),
    })
}

fn load(path: &Path) -> Vec<Value> {
    match std::fs::read(path).ok().and_then(|data| loads(&data).ok()) {
        Some(Value::Array(items)) if items.iter().all(Value::is_object) => {
            items.into_iter().filter(|item| item["files"].is_object()).collect()
        }
        _ => Vec::new(),
    }
}

fn with(report: &Value, values: &[(&str, Value)]) -> Value {
    let mut report = report.clone();
    for (name, value) in values {
        report[*name] = value.clone();
    }
    report
}

/// clean: nothing differs from HEAD. passed: a review saw exactly this content. stale: it saw something
/// else, and "stale" names the files. none: no review of this work.
pub fn review_state(git: &Git) -> Res<Value> {
    let Snapshot { head, files, unidentified, mixed } = snapshot(git)?;
    let (commit, here, layout) = (json!(head), json!(shown(&realpath(&git.root))), layout(git)?);
    let mut report = json!({"state": if files.is_empty() { "clean" } else { "none" }, "files": files.len(), "stale": [],
                            "unidentified": unidentified, "reviewed_at": null, "note": null});
    if files.is_empty() {
        return Ok(report);
    }
    // A review of work on another commit, or in another project of the same repository, is about
    // another change.
    let local: Vec<Value> = load(&layout.common_dir.join("pcdd-review.json")).into_iter().filter(|item| item["root"] == here).collect();
    let (mine, others): (Vec<&Value>, Vec<&Value>) = local.iter().partition(|item| item["head"] == commit);
    let seen = |receipt: &Value| [("reviewed_at", receipt["at"].clone()), ("note", receipt["note"].clone())];
    // Part of the reviewed work may be committed already: the review still covers the rest when what is
    // left, and what was committed, is exactly what it saw.
    for receipt in others.into_iter().rev().filter(|_| mixed.is_empty()) {
        // A review taken before the first commit comes before every commit.
        let before = match &receipt["head"] {
            Value::Null => true,
            head => head.as_str().is_some_and(|head| git.descends(head)),
        };
        let saw = receipt["files"].as_object().expect("it was checked on load");
        if !before || files.iter().any(|(name, state)| saw.get(name) != Some(state)) {
            continue;
        }
        let mut same = true;
        for (name, state) in saw.iter().filter(|(name, _)| !files.contains_key(*name)) {
            if json!(state_of(git, &layout.top, name)?.0) != *state {
                same = false;
                break;
            }
        }
        if same {
            return Ok(with(&with(&report, &seen(receipt)), &[("state", json!("passed"))]));
        }
    }
    for receipt in mine.into_iter().rev() {
        let saw = receipt["files"].as_object().expect("it was checked on load");
        let mut differing: BTreeSet<&String> = files.keys().chain(saw.keys()).filter(|name| files.get(*name) != saw.get(*name)).collect();
        differing.extend(&mixed);
        let found = with(&report, &seen(receipt));
        if differing.is_empty() {
            return Ok(with(&found, &[("state", json!("passed"))]));
        }
        if report["state"] == "none" {
            report = with(&found, &[("state", json!("stale")), ("stale", json!(differing))]);
        }
    }
    Ok(report)
}

/// Saves the receipt after the ledger was written, so one never exists without the other.
pub fn record_review(git: &Git, note: &str, write_ledger: impl FnOnce(&Value) -> Res<()>) -> Res<Value> {
    let Snapshot { head, files, unidentified, mixed } = snapshot(git)?;
    crate::project::interrupts::check()?;
    if files.is_empty() {
        return conflict("Nothing to review: no file differs from the last commit");
    }
    if !mixed.is_empty() {
        return conflict(format!("Staged content differs from the files on disk; stage or unstage first: {}", mixed.join(", ")));
    }
    let when = stamp(now());
    let files = Value::Object(files); // In order, because they come from a sorted list.
    let report = json!({"state": "passed", "files": files.as_object().map_or(0, Map::len), "stale": [], "unidentified": unidentified,
                        "reviewed_at": when, "note": note, "id": &digest(dumps(&files, Style::Spaced, true).as_bytes())[..8]});
    write_ledger(&report)?;
    let path = layout(git)?.common_dir.join("pcdd-review.json");
    let mut data = load(&path);
    data.push(json!({"at": when, "note": note, "head": head, "root": shown(&realpath(&git.root)), "files": files}));
    let extra = data.len().saturating_sub(KEEP);
    replace(&path, ".pcdd-review-", dumps(&json!(data[extra..]), Style::Spaced, true).as_bytes(), false)?;
    Ok(report)
}
