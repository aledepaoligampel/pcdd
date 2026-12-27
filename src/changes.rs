//! Change documents: their tasks, and the reviews that are still open.
use crate::project::Project;
use crate::specs::prose;
use crate::sys::{conflict, documents, split_lines, Fail, Res};
use regex::Regex;
use serde_json::{json, Map, Value};
use std::sync::LazyLock;

const UNREADABLE: &str = "Change document cannot be read";
const LEDGER: &str = "pcdd/reviews.md";

pub fn valid_name(name: &str) -> bool {
    name.split('-').all(|part| !part.is_empty() && part.bytes().all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit()))
}

pub fn change_path(name: &str) -> Res<String> {
    if !valid_name(name) {
        return conflict("Change name must use lowercase letters, digits and hyphens");
    }
    Ok(format!("pcdd/changes/{name}.md"))
}

/// Text of a file, without the mark that some editors put first.
pub fn decoded(data: &[u8]) -> Res<&str> {
    let data = data.strip_prefix(b"\xef\xbb\xbf").unwrap_or(data);
    std::str::from_utf8(data).map_err(|error| Fail::Invalid(error.to_string()))
}

static RISK: LazyLock<Regex> = LazyLock::new(|| {
    pattern(r"(?im)^[^\w\n]*(?:risk|riesgo)[^\w\n]*:[^\w\n]*(medium|high|medio|alto)\b")
});
/// The review itself has to say PASS, in capitals and right after its name: "Review: PASS",
/// "**Review**: PASS", "| Review | PASS", or a Review heading with PASS below it. A passing gate on the
/// same line, or tests that pass, are not the review.
static PASSED: LazyLock<Regex> = LazyLock::new(|| {
    pattern(r"(?i:\b(?:review|revisi[oó]n)\b)[^\w\n]*(?:\n+[^\w\n]*)?PASS\b")
});

fn pattern(text: &str) -> Regex {
    Regex::new(text).expect("a valid pattern")
}

/// The state, ID and description of a task: "- [x] T1 (S1) text".
fn task(line: &str) -> Option<(&str, &str, &str)> {
    let (state, rest) = line.strip_prefix("- [")?.split_once("] ")?;
    let (id, description) = rest.split_once(' ')?;
    let number = id.strip_prefix('T')?;
    let valid = matches!(state, " " | "x" | ">" | "!") && !number.is_empty() && number.chars().all(char::is_numeric);
    (valid && !description.is_empty()).then_some((state, id, description))
}

/// What is below the heading "## Tasks", up to the next one.
fn tasks_section(text: &str) -> Option<&str> {
    let mut start = 0;
    let mut found = None;
    for line in text.split_inclusive('\n') {
        match found {
            Some(from) if line.starts_with("## ") => return Some(&text[from..start]),
            None if line.ends_with('\n') && line.strip_prefix("## Tasks").is_some_and(|rest| rest.trim().is_empty()) => {
                found = Some(start + line.len());
            }
            _ => {}
        }
        start += line.len();
    }
    found.map(|from| &text[from..])
}

fn progress(project: &Project, name: &str) -> Res<Map<String, Value>> {
    let Some(data) = project.read(&change_path(name)?)? else {
        return conflict("Change document not found");
    };
    let text = std::str::from_utf8(&data).map_err(|error| Fail::Invalid(error.to_string()))?;
    let Some(section) = tasks_section(text) else {
        return conflict("Missing Tasks section");
    };
    let mut tasks = Map::new();
    for line in split_lines(section) {
        if line.trim().is_empty() || line.starts_with("<!--") {
            continue;
        }
        match task(line) {
            Some((state, id, description)) if !tasks.contains_key(id) => {
                tasks.insert(id.to_owned(), json!({"state": state, "description": description}));
            }
            _ => return conflict(format!("Invalid or duplicate task: {line}")),
        }
    }
    Ok(tasks)
}

fn in_state(tasks: &Map<String, Value>, state: &str) -> Vec<String> {
    tasks.iter().filter(|(_, task)| task["state"] == state).map(|(id, _)| id.clone()).collect()
}

pub fn status(project: &Project, change: Option<&str>) -> Res<Value> {
    project.pending()?;
    project.installation()?;
    let Some(name) = change else {
        return overview(project);
    };
    let tasks = progress(project, name)?;
    Ok(json!({"change": name, "completed": in_state(&tasks, "x").len(), "total": tasks.len(), "tasks": tasks,
              "acceptance": "requires_user_confirmation"}))
}

fn overview(project: &Project) -> Res<Value> {
    let mut names = documents(&project.path("pcdd/changes")?)?;
    names.retain(|name| valid_name(name));
    let (mut changes, mut skipped, mut problems, mut unreviewed) = (Vec::new(), Vec::new(), Vec::new(), Vec::new());
    for name in names {
        let tasks = match progress(project, &name) {
            Ok(tasks) => tasks,
            Err(error) => {
                let problem = if let Fail::Conflict(message) = error { message } else { UNREADABLE.into() };
                problems.push(json!({"change": name, "problem": problem}));
                skipped.push(name);
                continue;
            }
        };
        let completed = in_state(&tasks, "x").len();
        if completed < tasks.len() {
            changes.push(json!({"change": name, "completed": completed, "total": tasks.len(),
                                "active": in_state(&tasks, ">"), "blocked": in_state(&tasks, "!")}));
        } else if let Some(risk) = review_gap(project, &name).filter(|_| !tasks.is_empty()) {
            unreviewed.push(json!({"change": name, "risk": risk}));
        }
    }
    let reviews = pending_reviews(project, &mut problems);
    Ok(json!({"changes": changes, "skipped": skipped, "problems": problems, "reviews": reviews, "unreviewed": unreviewed}))
}

const BOX: &str = r"\\?\[\s*([^\]\s]{0,2})\s*\\?\]";

/// Reviews that work without a change document left open, from pcdd/reviews.md.
fn pending_reviews(project: &Project, problems: &mut Vec<Value>) -> Vec<String> {
    let data = project.read(LEDGER).and_then(|data| decoded(&data.unwrap_or_default()).map(str::to_owned));
    let Ok(text) = data else {
        problems.push(json!({"change": LEDGER, "problem": UNREADABLE}));
        return Vec::new();
    };
    if text.is_empty() {
        return Vec::new();
    }
    // People and tools write this file by hand. When in doubt a line is shown: only a clear closing
    // mark hides it, and an entry that cannot be read is said, never dropped. Examples are not entries.
    let entry = pattern(&format!(r"\A\s*(?:>\s*)*(?:[-*+•–—]\s*|\d+[.)]\s*)?[*_\x60]*{BOX}[*_\x60]*"));
    let boxes = pattern(BOX);
    let closing = |mark: &str| matches!(mark, "x" | "X" | "✓" | "✔" | "\u{445}" | "\u{425}"); // The last two are Cyrillic.
    let word = |mark: &str| !mark.is_empty() && mark.chars().all(char::is_alphanumeric);
    let (mut pending, mut commented) = (Vec::new(), false);
    for line in prose(&text) {
        // A comment is a line that starts one, up to the line that ends it; the marks inside an entry are text.
        if commented || line.trim_start().starts_with("<!--") {
            commented = !line.contains("-->");
            continue;
        }
        let Some(found) = entry.captures(line).filter(|found| !word(&found[1]) || closing(&found[1])) else {
            continue; // Prose, a footnote or a link.
        };
        let (rest, closed) = (&line[found[0].len()..], closing(&found[1]));
        // A closed line that holds another box may have swallowed the entry appended after it.
        let swallowed = closed && boxes.captures_iter(rest).any(|other| !word(&other[1]) || closing(&other[1]));
        if rest.trim().is_empty() || !rest.starts_with(char::is_whitespace) || swallowed {
            problems.push(json!({"change": LEDGER, "problem": format!("Invalid review line: {}", line.trim())}));
        } else if !closed {
            pending.push(rest.trim().to_owned());
        }
    }
    pending
}

/// Whether "pcdd review --pass --change name" wrote the review of this change in the ledger.
fn recorded(project: &Project, name: &str) -> bool {
    let Ok(data) = project.read(LEDGER) else {
        return false;
    };
    let line = pattern(&format!(r"(?m)^- \[x\] .*Review: PASS, .*\(change {}; ", regex::escape(name)));
    decoded(&data.unwrap_or_default()).is_ok_and(|text| line.is_match(text))
}

/// The risk of a finished change that asks for a review and records no review that passed.
///
/// Only what the document states is read: a risk written another way, as older documents do, is not
/// judged. A review counts when its name is followed by PASS, whatever the markup around them.
fn review_gap(project: &Project, name: &str) -> Option<&'static str> {
    let data = project.read(&change_path(name).ok()?).ok()??;
    let text = prose(decoded(&data).ok()?).join("\n");
    let risk = RISK.captures(&text)?;
    let passed = PASSED.is_match(&text);
    if passed || recorded(project, name) {
        return None;
    }
    Some(if matches!(risk[1].to_lowercase().as_str(), "medium" | "medio") { "medium" } else { "high" })
}

/// Creates the document of a change.
pub fn create(project: &Project, change: &str) -> Res<Value> {
    project.pending()?;
    project.installation()?;
    let name = change_path(change)?;
    if project.read(&name)?.is_some() {
        return conflict("Change already exists");
    }
    project.write(&name, Some(crate::project::CHANGE.replace("{{name}}", change).as_bytes()))?;
    Ok(json!({"path": name}))
}

/// Adds the line of a review that passed to the ledger.
pub fn write_review(project: &Project, line: &str) -> Res<()> {
    let data = project.read(LEDGER)?.unwrap_or_default();
    let ledger = decoded(&data)?;
    let gap = if ledger.is_empty() || ledger.ends_with('\n') { "" } else { "\n" };
    project.write(LEDGER, Some(format!("{ledger}{gap}{line}").as_bytes()))
}
