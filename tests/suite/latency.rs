//! What makes a command slow is starting Git: each read-only command asks it each thing once.
use crate::support::*;
use serde_json::{json, Value};
use std::collections::BTreeSet;
use std::fs;

/// A project with work to commit, and the way to see which questions a command asks Git.
fn watched() -> (Project, impl Fn(&str) -> (Value, Vec<String>)) {
    let project = Project::committed();
    project.config(json!({"gate": ["true"], "risk": {"medium": ["src/**"]}}));
    project.put("src/app.txt", "one");
    project.commit();
    project.put("src/app.txt", "two");
    project.put("new.txt", "new");
    let (folder, log, path) = (project.beside("bin"), project.beside("git.log"), std::env::var("PATH").unwrap());
    let git = std::env::split_paths(&path).map(|folder| folder.join("git")).find(|git| git.exists()).unwrap();
    fs::create_dir(&folder).unwrap();
    fs::write(folder.join("git"), format!("#!/bin/sh\necho \"$*\" >> '{}'\nexec '{}' \"$@\"\n", log.display(), git.display())).unwrap();
    chmod(&folder.join("git"), 0o755);
    let project = project.env("PATH", &format!("{}:{path}", folder.display()));
    let asked = project.clone();
    (project, move |args| {
        fs::write(&log, "").unwrap();
        let report = asked.ok(args);
        (report, fs::read_to_string(&log).unwrap().lines().map(str::to_owned).collect())
    })
}

#[test]
fn each_command_asks_git_as_little_as_it_can() {
    let (project, calls) = watched();
    assert_eq!(calls("status").1, [""; 0]);
    let (report, asked) = calls("risk");
    assert_eq!((&report["level"], &report["review"]["state"], &report["review_due"]), (&json!("medium"), &json!("none"), &json!(true)));
    assert!(asked.len() <= 8 && asked.iter().collect::<BTreeSet<_>>().len() == asked.len(), "{asked:?}");
    let (report, asked) = calls("review");
    assert_eq!(report["state"], "none");
    assert!(asked.len() <= 6, "{asked:?}");
    assert_eq!(project.ok("gate")["result"], "passed");
    let (report, asked) = calls("gate");
    assert_eq!(report["result"], "reused");
    assert!(asked.len() <= 3, "{asked:?}");
}
