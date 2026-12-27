//! review: which content was reviewed, and when one is due.
use crate::support::*;
use serde_json::{json, Value};
use std::fs;
use std::os::unix::process::CommandExt;
use std::time::{Duration, Instant};

fn state(project: &Project) -> (String, Value) {
    let mut report = project.ok("review");
    (report["state"].as_str().unwrap().into(), report["stale"].take())
}

fn is(name: &str, stale: Value) -> (String, Value) {
    (name.into(), stale)
}

#[test]
fn a_review_covers_exactly_the_content_it_saw() {
    let project = Project::committed();
    assert_eq!(state(&project), is("clean", json!([])));
    assert_eq!(project.fails("review --pass nothing")["error"]["code"], "conflict");
    project.put("app.txt", "two");
    project.put("new.txt", "new");
    assert_eq!(state(&project), is("none", json!([])));
    let report = project.ok(["review", "--pass", "one reviewer, two defects fixed"]);
    assert_eq!((&report["state"], &report["files"]), (&json!("passed"), &json!(2)));
    assert_eq!(state(&project), is("passed", json!([])));
    // Edited after the review: the receipt no longer covers what would be committed.
    project.put("app.txt", "three");
    assert_eq!(state(&project), is("stale", json!(["app.txt"])));
    project.put("other.txt", "later");
    assert_eq!(state(&project), is("stale", json!(["app.txt", "other.txt"])));
    project.remove("other.txt");
    project.put("app.txt", "two");
    assert_eq!(state(&project), is("passed", json!([])));
    project.remove("new.txt");
    assert_eq!(state(&project), is("stale", json!(["new.txt"])));
    project.put("new.txt", "new");
    // Committing the reviewed content leaves nothing to review; a later change starts over.
    project.commit();
    assert_eq!(state(&project), is("clean", json!([])));
    project.put("app.txt", "four");
    assert_eq!(state(&project), is("none", json!([])));
    assert!(project.human("review").contains("not reviewed"));
}

#[test]
fn the_review_is_written_down_and_closes_its_change() {
    let project = Project::committed();
    let document = "# roles\n\nRisk: high, item 2\n\n## Tasks\n- [x] T1 (S1) Done\n";
    project.put("pcdd/changes/roles.md", document);
    project.put("pcdd/reviews.md", "- [!] medium, item 3: an older one, still pending");
    project.put("app.txt", "two");
    assert_eq!(project.ok("status")["unreviewed"], json!([{"change": "roles", "risk": "high"}]));
    project.ok(["review", "--pass", "two reviewers; nothing to fix", "--change", "roles"]);
    let ledger = project.text("pcdd/reviews.md");
    let lines: Vec<&str> = ledger.lines().collect();
    assert_eq!(lines[0], "- [!] medium, item 3: an older one, still pending");
    let line = regex::Regex::new(r"^- \[x\] \d{4}-\d\d-\d\d Review: PASS, two reviewers; nothing to fix \(change roles; 1 file; [0-9a-f]{8}\)$").unwrap();
    assert!(line.is_match(lines[1]), "{}", lines[1]);
    let status = project.ok("status");
    assert_eq!((&status["unreviewed"], &status["reviews"]), (&json!([]), &json!(["medium, item 3: an older one, still pending"])));
    // The documents of the change and the ledger are not the reviewed content.
    project.put("pcdd/changes/roles.md", format!("{document}\n## Evidence\nMore notes.\n"));
    assert_eq!(state(&project), is("passed", json!([])));
    assert_eq!(project.fails(["review", "--pass", "x", "--change", "Not A Name"])["error"]["code"], "conflict");
}

#[test]
fn the_risk_floor_says_when_a_review_is_due() {
    let project = Project::committed();
    assert_eq!(project.ok("risk")["review_due"], Value::Null);
    project.put("notes.txt", "x");
    assert!(project.human("risk").contains("no risk zones"));
    project.config(json!({"risk": {"medium": ["app.txt"]}}));
    project.commit();
    project.put("notes.txt", "low");
    let report = project.ok("risk");
    assert_eq!((&report["level"], &report["review_due"]), (&json!("low"), &json!(false)));
    assert!(project.human("risk").contains("asks for no review"));
    project.put("app.txt", "two");
    let report = project.ok("risk");
    assert_eq!((&report["level"], &report["review_due"], &report["review"]["state"]), (&json!("medium"), &json!(true), &json!("none")));
    assert!(project.human("risk").contains("asks for a review"));
    project.ok(["review", "--pass", "one reviewer"]);
    assert_eq!(project.ok("risk")["review_due"], false);
    project.put("app.txt", "three");
    let report = project.ok("risk");
    assert_eq!((&report["review_due"], &report["review"]["state"]), (&json!(true), &json!("stale")));
    assert!(project.human("risk").contains("app.txt"));
    // Reviewed and committed work is not due again.
    project.ok("review --pass again");
    project.commit();
    let report = project.ok("risk --base HEAD~1");
    assert_eq!((&report["level"], &report["review"]["state"], &report["review_due"]), (&json!("medium"), &json!("clean"), &Value::Null));
}

#[test]
fn what_is_staged_must_be_what_the_review_saw() {
    let project = Project::committed();
    project.put("app.txt", "bug");
    project.git("add app.txt");
    project.put("app.txt", "fixed");
    // A commit would take the staged version, which is not the one on disk that was reviewed.
    assert_eq!(project.fails("review --pass rev")["error"]["code"], "conflict");
    project.git("add app.txt");
    project.ok("review --pass rev");
    assert_eq!(state(&project), is("passed", json!([])));
    project.put("app.txt", "other");
    project.git("add app.txt");
    project.put("app.txt", "fixed");
    assert_eq!(state(&project), is("stale", json!(["app.txt"])));
    // A staged deletion of a file the review saw edited is not what was reviewed either.
    project.git("add app.txt");
    project.ok("review --pass rev");
    project.git("rm -q --cached app.txt");
    assert_eq!(state(&project), is("stale", json!(["app.txt"])));
}

#[test]
fn a_receipt_belongs_to_its_project_and_survives_odd_files() {
    let project = Project::committed();
    let other = project.at(project.path("other"));
    other.ok("init");
    other.put("app.txt", "theirs");
    project.commit();
    project.put("app.txt", "mine");
    other.put("app.txt", "theirs, edited");
    // A nested repository is someone else's content: it is named, and the rest is still compared.
    let vendor = project.at(project.path("vendor"));
    vendor.git("init -q");
    vendor.put("lib.txt", "x");
    vendor.commit();
    let report = project.ok("review --pass rev");
    assert_eq!((&report["state"], &report["unidentified"]), (&json!("passed"), &json!(["vendor/"])));
    // Another project in the same repository has its own work, never reviewed.
    assert_eq!(state(&other).0, "none");
    assert_eq!(project.ok("risk")["review"]["state"], "passed");
    // What cannot be read as content is still compared by what it points to.
    vendor.put("lib.txt", "y");
    assert_eq!(state(&project), is("stale", json!(["vendor/"])));
    vendor.put("lib.txt", "x");
    project.link("link", "/usr/share");
    assert_eq!(state(&project), is("stale", json!(["link"])));
    project.ok("review --pass again");
    project.remove("link");
    project.link("link", "/usr/lib");
    assert_eq!(state(&project), is("stale", json!(["link"])));
}

#[test]
fn the_ledger_line_is_always_one_the_program_can_read_back() {
    let project = Project::committed();
    project.put("app.txt", "two");
    assert_eq!(project.fails(["review", "--pass", "  "])["error"]["code"], "conflict");
    assert_eq!(project.fails("review --pass x --change missing")["error"]["code"], "conflict");
    project.ok(["review", "--pass", "fixed the - [ ] box and [x] #3:\ndone"]);
    let status = project.ok("status");
    assert_eq!((&status["problems"], &status["reviews"]), (&json!([]), &json!([])));
    assert!(project.text("pcdd/reviews.md").contains("fixed the - ( ) box and (x) #3: done"));
    // A ledger that cannot be written leaves no receipt behind.
    project.remove("pcdd/reviews.md");
    fs::create_dir(project.path("pcdd/reviews.md")).unwrap();
    project.put("app.txt", "three");
    project.fails("review --pass again");
    assert_eq!(state(&project).0, "stale");
}

#[test]
fn a_review_still_covers_what_is_left_after_committing_part_of_it() {
    let project = Project::committed();
    for name in ["a.txt", "b.txt", "c.txt"] {
        project.put(name, "reviewed");
    }
    project.ok("review --pass rev");
    project.git("add a.txt");
    project.git("commit -qm first");
    assert_eq!(state(&project), is("passed", json!([])));
    // What is left has to be what the review saw, and so does what was committed.
    project.put("b.txt", "edited");
    assert_eq!(state(&project).0, "none");
    project.put("b.txt", "reviewed");
    project.put("d.txt", "new");
    assert_eq!(state(&project).0, "none");
    project.remove("d.txt");
    project.git("add b.txt");
    project.git("commit -qm second");
    assert_eq!(state(&project), is("passed", json!([])));
    project.put("a.txt", "changed after its commit");
    assert_eq!(state(&project).0, "none");
}

#[test]
fn a_review_taken_before_the_first_commit_covers_what_is_left_too() {
    let project = Project::empty();
    project.git("init -q");
    project.ok("init");
    project.put("a.txt", "a");
    project.put("b.txt", "b");
    assert_eq!(project.ok("review --pass rev")["state"], "passed");
    project.git("add a.txt");
    project.git("commit -qm first");
    assert_eq!(state(&project).0, "passed");
}

#[test]
fn without_git_there_is_nothing_to_identify() {
    let project = Project::installed();
    assert_eq!(project.fails("review")["error"]["code"], "conflict");
}

#[test]
fn an_interrupted_review_records_nothing() {
    let project = Project::committed();
    project.put("new.txt", "new");
    let (bin, asked, path) = (project.beside("bin"), project.beside("asked"), std::env::var("PATH").unwrap());
    fs::create_dir(&bin).unwrap();
    // Git is slow to say which commit this is, so the signal finds it working.
    fs::write(bin.join("git"), format!("#!/bin/sh\ncase \"$*\" in *--verify*) touch '{}'; exec sleep 10;; esac\nPATH='{path}' exec git \"$@\"\n",
                                       asked.display())).unwrap();
    chmod(&bin.join("git"), 0o755);
    let slow = project.env("PATH", &format!("{}:{path}", bin.display()));
    let start = Instant::now();
    let mut child = slow.command(["review", "--pass", "nobody finished this"]).process_group(0).spawn().unwrap();
    while !asked.exists() && start.elapsed() < Duration::from_secs(8) {
        std::thread::sleep(Duration::from_millis(20));
    }
    std::thread::sleep(Duration::from_millis(100));
    // As Ctrl+C does: to the program and to the Git that it started.
    unsafe { libc::kill(-(child.id() as i32), libc::SIGINT) };
    assert_eq!(child.wait().unwrap().code(), Some(130));
    assert!(start.elapsed() < Duration::from_secs(9));
    assert!(!project.exists("pcdd/reviews.md") && !project.exists(".git/pcdd-review.json") && !project.exists(".pcdd/lock"));
    assert_eq!(state(&project), is("none", json!([])));
}
