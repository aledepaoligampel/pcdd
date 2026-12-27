//! status: tasks, pending reviews and finished changes without one.
use crate::support::*;
use serde_json::json;
use std::fs;

#[test]
fn a_change_reports_its_progress_without_writes() {
    let project = Project::installed();
    project.ok("new example");
    project.put("pcdd/changes/example.md", "# Example\n\n## Tasks\n\n- [x] T1 (S1) Done\n- [>] T2 (S2) Working\n\n## Evidence\nT1 passed\n");
    project.put(".pcdd/lock", "other-process");
    let before = project.snapshot();
    let report = project.ok("status example");
    assert_eq!(project.snapshot(), before);
    assert_eq!((&report["change"], &report["completed"], &report["total"]), (&json!("example"), &json!(1), &json!(2)));
    assert_eq!(report["acceptance"], "requires_user_confirmation");
    assert!(report.get("recorded_seconds").is_none());
    project.put("pcdd/changes/example.md", "## Tasks\n- [x] T1 duplicate\n- [ ] T1 duplicate\n");
    project.fails("status example");
    // A document that exists is never replaced, and a name cannot lead elsewhere.
    for name in ["example", "../example", "Example", "a--b", ""] {
        project.refuses(["new", name]);
    }
}

#[test]
fn without_a_change_it_lists_the_active_ones_and_says_what_to_fix_in_the_rest() {
    let project = Project::installed();
    assert_eq!(project.ok("status"), json!({"changes": [], "skipped": [], "problems": [], "reviews": [], "unreviewed": []}));
    for (name, text) in [
        ("alpha.md", "## Tasks\n- [x] T1 Done\n"),
        ("beta.md", "## Tasks\n- [x] T1 Done\n- [>] T2 Working\n- [ ] T3 Next\n"),
        ("gamma.md", "## Tasks\n- [!] T1 Waiting\n- [>] T2 Working\n"),
        ("legacy.md", "## Tasks\n| ID | Task |\n|---|---|\n| T1 | Old |\n"),
        ("untitled.md", "# Untitled\n"),
        ("zero.md", "## Tasks\n"),
        ("notes.txt", "ignored"),
    ] {
        project.put(&format!("pcdd/changes/{name}"), text);
    }
    let before = project.snapshot();
    assert_eq!(project.ok("status"), json!({
        "changes": [
            {"change": "beta", "completed": 1, "total": 3, "active": ["T2"], "blocked": []},
            {"change": "gamma", "completed": 0, "total": 2, "active": ["T2"], "blocked": ["T1"]},
        ],
        "skipped": ["legacy", "untitled"],
        "problems": [
            {"change": "legacy", "problem": "Invalid or duplicate task: | ID | Task |"},
            {"change": "untitled", "problem": "Missing Tasks section"},
        ],
        "reviews": [], "unreviewed": [],
    }));
    assert_eq!(project.snapshot(), before);
    if !root_user() {
        chmod(&project.path("pcdd/changes/alpha.md"), 0);
        assert_eq!(project.ok("status")["skipped"], json!(["alpha", "legacy", "untitled"]));
    }
}

#[test]
fn a_finished_risky_change_without_a_review_line_is_a_warning() {
    let project = Project::installed();
    let done = "\n## Tasks\n- [x] T1 (S1) Done\n";
    let evidence = |risk: &str, line: &str| format!("Risk: {risk}{done}## Evidence\n{line}\n");
    let documents = [
        // Finished, high risk, and the review is only mentioned in passing: nothing says it happened.
        ("viewer", format!("Risk: high, item 2 (access){done}## Continuation\nRevisión individual por alcance del ejercicio.\n")),
        ("spanish", format!("**Riesgo:** medio, ítem 3{done}")),
        ("reviewed", evidence("high, item 2 (access)", "- Review: PASS, one reviewer, two defects fixed.")),
        ("low", format!("Risk: none{done}")),
        ("older", format!("Risk: item 3 (a public command changes){done}")),
        ("open", "Risk: high, item 1\n## Tasks\n- [x] T1 Done\n- [!] T2 Review pending\n".into()),
        ("example", format!("```\nRisk: high, item 1\n```\nRisk: none{done}")),
        // A review line that does not say PASS is not a closed review.
        ("pending", evidence("high, item 1", "Review: pending, no fresh agent was available")),
        ("changes", evidence("medium, item 3", "Review: CHANGES, two defects not yet fixed")),
        ("empty", evidence("medium, item 3", "Review:\nSomething else passed, as in PASS.")),
        // The same record written the other ways people write it.
        ("bold", evidence("high, item 1", "**Review**: PASS, one reviewer")),
        ("table", evidence("high, item 1", "| Review | PASS, reviewer X |")),
        ("heading", format!("Risk: high, item 1{done}## Review\n\nPASS, two reviewers.\n")),
        ("task", "Risk: high, item 1\n## Tasks\n- [x] T1 (S1) Done\n- [x] T2 (S1) Independent review: PASS by one reviewer\n".into()),
        // PASS has to follow the review itself: a passing gate, or tests that pass, are not the review.
        ("gate", evidence("high, item 1", "- Review pending, no fresh agent available. Gate: PASS.")),
        ("lower", evidence("high, item 1", "- Review skipped for now; all tests pass.")),
        ("negated", evidence("medium, item 3", "Review: did not PASS, two defects open")),
        ("failed", evidence("medium, item 3", "Review: FAIL. Gate PASS.")),
        // A label alone, with the level in a later paragraph, states no risk.
        ("label", format!("Risk:\n\nMedium-sized refactor of the reports.{done}")),
    ];
    for (name, text) in documents {
        project.put(&format!("pcdd/changes/{name}.md"), format!("# {name}\n\n## Specs\n\n{text}"));
    }
    let before = project.snapshot();
    let report = project.ok("status");
    assert_eq!(field(&report["unreviewed"], "change"),
               ["changes", "empty", "failed", "gate", "lower", "negated", "pending", "spanish", "viewer"]);
    assert_eq!(report["unreviewed"][7], json!({"change": "spanish", "risk": "medium"}));
    assert_eq!(report["unreviewed"][8], json!({"change": "viewer", "risk": "high"}));
    assert_eq!(field(&report["changes"], "change"), ["open"]);
    assert_eq!(project.snapshot(), before);
    let human = project.human("status");
    assert!(human.contains("viewer (high)") && human.contains("Review: PASS"));
    assert!(!human.replace("unreviewed", "").contains("reviewed"));
}

#[test]
fn the_reviews_that_small_work_left_pending_are_listed() {
    let project = Project::installed();
    let ledger = "pcdd/reviews.md";
    project.put(ledger, "# Pending reviews\n\nWork without a change document.\n\n\
        - [!] medium, item 2: cashier role (shop/store.py)\n- [x] medium, item 3: decimal comma in the export\n\
        - [ ] high, item 7: rounding of totals\n");
    let before = project.snapshot();
    assert_eq!(project.ok("status")["reviews"], json!(["medium, item 2: cashier role (shop/store.py)", "high, item 7: rounding of totals"]));
    assert_eq!(project.snapshot(), before);
    let human = project.human("status");
    assert!(human.contains("Pending reviews") && human.contains("cashier role") && !human.contains("decimal comma"));
    // Another common way of writing the line still counts; one that cannot be read is said, not dropped.
    project.put(ledger, [
        "  * [!] medium, item 3: indented star", "1. **[ ]** high, item 1: numbered and bold", "-[!] medium, item 5: no space",
        "- [X] medium, item 9: closed in capitals, it fixed the \"[y]\" label",
        "Prose that mentions [x] is not an entry. Lines marked [!] are pending.",
        "<!-- - [!] risk, item: what changed -->",
        "- [] medium, item 4: a box left empty", "- [~] medium, item 6: a mark PCDD does not know",
        "- [!] low, item 8: fixed a - [ ] parsing bug",
        "- [!] high, item 7: the \"[x]\" toggle writes wrong amounts",
        "- [x] medium, item 2: closed, then appended without a newline- [!] high, item 1: lost",
        "- [x] medium, item 2: old closed - [!] high, item 1: appended after a space",
        // When in doubt the line is shown: only a clear closing mark hides it.
        "> - [ ! ] low, item 1: quoted, spaces in the box", "• [!] low, item 2: another bullet",
        "- \\[!\\] low, item 3: escaped", "[!] low, item 5: no bullet",
        "- [✓] low, item 4: closed with a tick", "- [1] a footnote",
        "```", "- [!] an example in a fence", "```", "<!--", "- [!] an example in a comment", "-->",
        // Comment marks inside an entry do not open a comment.
        "- [!] low, item 6: mentions <!-- in a template", "- [!] low, item 7: between",
        "- [!] low, item 8: mentions --> at the end",
        "1. [x] closed one2. [!] high, item 2: swallowed by a number", "[x] closed [!] high, item 3: swallowed with no bullet", "",
    ].join("\n"));
    let report = project.ok("status");
    assert_eq!(report["reviews"], json!([
        "medium, item 3: indented star", "high, item 1: numbered and bold", "medium, item 5: no space",
        "medium, item 4: a box left empty", "medium, item 6: a mark PCDD does not know", "low, item 8: fixed a - [ ] parsing bug",
        "high, item 7: the \"[x]\" toggle writes wrong amounts", "low, item 1: quoted, spaces in the box", "low, item 2: another bullet",
        "low, item 3: escaped", "low, item 5: no bullet", "low, item 6: mentions <!-- in a template", "low, item 7: between",
        "low, item 8: mentions --> at the end"]));
    let problems = ["- [x] medium, item 2: closed, then appended without a newline- [!] high, item 1: lost",
                    "- [x] medium, item 2: old closed - [!] high, item 1: appended after a space",
                    "1. [x] closed one2. [!] high, item 2: swallowed by a number",
                    "[x] closed [!] high, item 3: swallowed with no bullet"];
    assert_eq!(field(&report["problems"], "problem"), problems.map(|line| format!("Invalid review line: {line}")));
    assert!(field(&report["problems"], "change").iter().all(|name| name == ledger));
    fs::write(project.path(ledger), b"- [!] se\xf1al\n").unwrap();
    assert!(project.human("status").contains(ledger));
}
