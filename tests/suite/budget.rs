//! tests: the limit on how many test lines a change adds.
use crate::support::*;
use serde_json::{json, Value};
use std::fs;

fn lines(count: usize, word: &str) -> String {
    (0..count).map(|number| format!("{word} {number}\n\n")).collect() // Blank lines do not count.
}

fn limit() -> Value {
    json!({"files": ["tests/**"], "max_ratio": 1.0, "free_lines": 2})
}

/// Settings with the gate that counts its runs.
fn config(project: &Project, mut values: Value) {
    values["gate"] = json!([COUNT]);
    project.config(values);
}

fn repository() -> Project {
    let project = Project::empty();
    project.git("init -q");
    project.ok("init");
    project.put("app.py", lines(3, "old"));
    project.put("tests/test_app.py", lines(4, "check"));
    config(&project, json!({"tests": limit()}));
    project.commit();
    project
}

fn measured(project: &Project) -> (String, i64, i64, i64) {
    let report = project.ok("tests");
    let number = |name: &str| report[name].as_i64().unwrap();
    (report["state"].as_str().unwrap().into(), number("test_lines"), number("code_lines"), number("limit"))
}

fn is(state: &str, tests: i64, code: i64, limit: i64) -> (String, i64, i64, i64) {
    (state.into(), tests, code, limit)
}

fn over(project: &Project) -> bool {
    measured(project).0 == "over"
}

#[test]
fn only_code_and_tests_that_are_not_committed_count() {
    let project = repository();
    assert_eq!(measured(&project), is("within", 0, 0, 2));
    project.put("app.py", lines(3, "old") + &lines(5, "new"));
    project.put("tests/test_new.py", lines(7, "line"));
    assert_eq!(measured(&project), is("within", 7, 5, 7));
    // Documents, data, lockfiles, binaries and the kit do not make room for more tests, nor use it.
    for name in ["README.md", "data.json", "yarn.lock", "tests/fixture.csv", "tests/__snapshots__/x.ambr", "gradle.lockfile",
                 "Package.resolved", ".terraform.lock.hcl", "notebook.ipynb", ".pcdd/note.py"] {
        project.put(name, lines(50, "line"));
    }
    project.put("image.bin", b"\0\n".repeat(50));
    assert_eq!(measured(&project), is("within", 7, 5, 7));
    project.git("add -A");
    assert_eq!(measured(&project), is("within", 7, 5, 7));
    project.commit();
    assert_eq!(measured(&project), is("within", 0, 0, 2));
}

#[test]
fn moving_or_merging_tests_is_free_and_moving_code_makes_no_room() {
    let project = repository();
    for (from, to) in [("tests/test_app.py", "tests/test_moved.py"), ("app.py", "moved.py")] {
        fs::rename(project.path(from), project.path(to)).unwrap();
    }
    assert_eq!(measured(&project), is("within", 0, 0, 2));
    project.put("tests/test_moved.py", lines(1, "line"));
    assert_eq!(measured(&project).1, -3);
    project.git("checkout -q .");
    project.remove("tests/test_moved.py");
    project.remove("moved.py");
    // Where the disk ignores case, both names open the same file.
    project.git("mv app.py App.py");
    project.git("mv tests/test_app.py tests/Test_app.py");
    assert_eq!(measured(&project), is("within", 0, 0, 2));
    if project.exists("APP.py") {
        project.git("rm -q --cached App.py tests/Test_app.py"); // The same rename, before Git is told about it.
        assert_eq!(measured(&project), is("within", 0, 0, 2));
    }
    project.git("config core.ignorecase true");
    config(&project, json!({"tests": {"files": ["Tests/**"], "max_ratio": 1.0, "free_lines": 2}}));
    project.commit();
    project.put("tests/new.py", lines(5, "line"));
    assert_eq!(measured(&project), is("over", 5, 0, 2));
}

#[test]
fn the_gate_stops_before_its_commands_even_with_a_saved_result() {
    let project = repository();
    project.put("tests/test_app.py", lines(6, "check"));
    assert_eq!(project.ok("gate")["result"], "passed");
    project.put("tests/test_app.py", lines(7, "check"));
    let report = project.fails("gate");
    assert_eq!((&report["result"], &report["reason"], &report["commands"]), (&json!("failed"), &json!("tests"), &json!([])));
    assert_eq!(report["tests"]["files"], json!([{"path": "tests/test_app.py", "lines": 3}]));
    assert_eq!(project.fails("gate --force")["reason"], "tests");
    assert_eq!(project.runs(), 1);
    let text = project.human_fails("gate");
    assert!(text.contains("tests/test_app.py") && text.contains("--allow"), "{text}");
    // The content passed without a limit; the saved result does not hide that it is over it now.
    project.git("checkout -q .");
    config(&project, json!({}));
    project.commit();
    project.put("tests/test_app.py", lines(7, "check"));
    assert_eq!(project.ok("gate")["result"], "passed");
    assert_eq!(project.ok("gate")["result"], "reused");
}

#[test]
fn an_exception_covers_what_was_measured_until_the_commit() {
    let project = repository();
    let test = |count| project.put("tests/test_app.py", lines(count, "check"));
    project.error(["tests", "--allow", "nothing to allow"]);
    test(8);
    project.error(["tests", "--allow", "  "]);
    let report = project.ok(["tests", "--allow", "the user accepted it"]);
    assert_eq!((&report["state"], &report["note"]), (&json!("allowed"), &json!("the user accepted it")));
    assert_eq!(project.ok("gate")["tests"]["note"], "the user accepted it");
    assert_eq!(project.ok("gate")["result"], "reused");
    assert!(project.human("gate").contains("the user accepted it"));
    test(9);
    assert_eq!(project.fails("gate")["reason"], "tests");
    test(8);
    project.commit();
    test(12);
    assert!(over(&project));
    // A change that removes the limit still says why it passed, also when the result is reused.
    config(&project, json!({}));
    project.ok(["tests", "--allow", "still needed"]);
    for _ in 0..2 {
        assert_eq!(project.ok("gate")["tests"]["note"], "still needed");
    }
    // With two settings in force, code added later does not cancel it, whichever becomes the tighter one.
    config(&project, json!({"tests": {"files": ["tests/**", "e2e/**"], "max_ratio": 0, "free_lines": 5}}));
    test(13);
    project.put("e2e/flow.py", lines(1, "line"));
    project.ok("tests --allow both");
    let now = |project: &Project| (measured(project).0, measured(project).1);
    assert_eq!(now(&project), ("allowed".into(), 5));
    project.put("app.py", lines(3, "old") + &lines(30, "new"));
    assert_eq!(now(&project), ("allowed".into(), 6));
    project.put("app.py", lines(3, "old"));
    test(14); // Each setting allows the figure it measured, not the other's.
    assert_eq!(now(&project), ("over".into(), 6));
}

#[test]
fn a_change_cannot_loosen_its_own_limit() {
    let project = repository();
    project.put("tests/test_app.py", lines(7, "check"));
    for loose in [json!({"tests": {"files": ["tests/**"], "free_lines": 500}}), json!({"tests": {"files": ["other/**"]}}), json!({})] {
        config(&project, loose.clone());
        assert_eq!(measured(&project), is("over", 3, 0, 2), "{loose}");
        assert_eq!(project.fails("gate")["reason"], "tests");
    }
    config(&project, json!({"tests": limit(), "gate_ignore": ["tests/**"]}));
    assert!(over(&project));
    // Neither by counting as tests the code it deletes, nor by no longer ignoring what it generated.
    project.remove("app.py");
    config(&project, json!({"tests": {"files": ["tests/**", "app.py"], "max_ratio": 1.0, "free_lines": 2}}));
    assert!(over(&project));
    project.git("checkout -q .");
    config(&project, json!({"tests": limit(), "gate_ignore": ["gen/**"]}));
    project.commit();
    project.put("gen/code.py", lines(50, "line"));
    project.put("tests/test_app.py", lines(7, "check"));
    config(&project, json!({"tests": limit()}));
    assert!(over(&project));
    // Nor by going back to a result saved before the limit was committed.
    project.git("checkout -q .");
    config(&project, json!({}));
    project.commit();
    project.put("tests/test_app.py", lines(20, "check"));
    assert_eq!(project.ok("gate")["result"], "passed");
    config(&project, json!({"tests": limit()}));
    project.git("add .pcdd/config.json");
    project.git("commit -qm limit");
    config(&project, json!({}));
    assert_eq!(project.fails("gate")["reason"], "tests");
    project.git("checkout -q .");
    project.remove("gen/code.py");
    config(&project, json!({"tests": {"files": ["tests/**"], "free_lines": 0, "max_ratio": 0.29}}));
    project.put("app.py", lines(3, "old") + &lines(100, "new"));
    project.put("tests/test_app.py", project.git("show HEAD:tests/test_app.py") + &lines(29, "line"));
    assert_eq!(measured(&project), is("within", 29, 100, 29));
}

#[test]
fn without_a_limit_or_a_commit_nothing_is_measured() {
    let project = repository();
    config(&project, json!({}));
    project.commit();
    project.put("tests/test_app.py", lines(500, "line"));
    assert_eq!(project.ok("tests")["state"], "none");
    assert!(project.ok("gate").get("tests").is_none());
    // The defaults apply to what the project does not set.
    config(&project, json!({"tests": {"files": ["tests/**"]}}));
    assert_eq!(measured(&project).3, 100);
    project.git("update-ref -d HEAD");
    assert_eq!(project.ok("tests")["state"], "none");
}

#[test]
fn a_merge_does_not_answer_for_the_other_branch() {
    let project = repository();
    project.git("checkout -qb other");
    project.put("tests/test_other.py", lines(50, "line"));
    project.commit();
    project.git("checkout -q -");
    project.git("merge -q --no-commit --no-ff other");
    assert_eq!(project.ok("tests")["state"], "none");
}

#[test]
fn a_project_in_a_subfolder_measures_only_itself() {
    let top = repository();
    top.put("outside.py", lines(40, "line"));
    let project = top.at(top.path("sub"));
    project.ok("init");
    project.put("tests/test_a.py", lines(2, "line"));
    config(&project, json!({"tests": limit()}));
    top.commit();
    top.put("outside.py", lines(90, "line"));
    project.put("tests/test_a.py", lines(6, "line"));
    assert_eq!(measured(&project), is("over", 4, 0, 2));
}

#[test]
fn invalid_settings_are_rejected() {
    let project = repository();
    for value in [json!([]), json!({}), json!({"files": []}), json!({"files": ["{a,b}"]}), json!({"files": ["t"], "max_ratio": -1}),
                  json!({"files": ["t"], "max_ratio": true}), json!({"files": ["t"], "max_ratio": 1e308}),
                  json!({"files": ["t"], "free_lines": 1.5}), json!({"files": ["t"], "other": 1})] {
        config(&project, json!({"tests": value}));
        project.error("tests");
    }
}
