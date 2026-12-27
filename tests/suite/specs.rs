//! specs: the living rules of each module, and the changes that name them.
use crate::support::*;
use serde_json::{json, Value};
use std::fs;

const SPEC: &str = "# stock

## Rules

- R1 (stock S2) Stock never goes below zero in a warehouse.
  Why: a negative balance hides a counting error.
  Tests: `tests/stock.test.ts`.
- R2 (stock S5, count S3) A confirmed count replaces the balance of its warehouse only.

## Removed

- R3 (transfers S4) Transfers needed two approvals.

## Unconfirmed

- Does a reverted adjustment keep its number?
";
const RULE: &str = "- R2 (stock S5, count S3) A confirmed count replaces the balance of its warehouse only.";
const STOCK: &str = "pcdd/specs/stock.md";

fn change(project: &Project, name: &str, specs: &str) {
    project.put(&format!("pcdd/changes/{name}.md"),
                format!("# {name}\n\n## Specs\n\n{specs}\n\n## Tasks\n\n- [x] T1 (S1) Done\n\n## Log\n\nstock R77 in the log is history\n"));
}

/// The problems of one version of the stock module; it passes only without them.
#[track_caller]
fn problems(project: &Project, text: &str) -> Vec<String> {
    project.put(STOCK, text);
    let ran = project.run("--json specs");
    let found = field(&ran.json()["problems"], "problem");
    assert_eq!(ran.code == 0, found.is_empty());
    found
}

#[test]
fn a_project_without_specs_has_nothing_to_report() {
    let project = Project::installed();
    assert_eq!(project.ok("specs"), json!({"specs": [], "problems": [], "warnings": [], "skipped": []}));
    assert_eq!(project.ok("doctor")["warnings"], json!(["Configure project gate before committing"]));
}

#[test]
fn each_module_is_listed_with_its_counts() {
    let project = Project::installed();
    project.put(STOCK, SPEC);
    project.put("pcdd/specs/prices.md", "# prices\n\n## Rules\n\n- R1 (prices S1) A price has two decimals.\n");
    project.put("pcdd/specs/Not A Module.md", "x");
    assert_eq!(project.ok("specs"), json!({
        "specs": [{"module": "prices", "rules": 1, "removed": 0, "unconfirmed": 0, "lines": 5},
                  {"module": "stock", "rules": 2, "removed": 1, "unconfirmed": 1, "lines": SPEC.lines().count()}],
        "problems": [], "warnings": [], "skipped": ["Not A Module"]}));
    assert!(project.human("specs").contains("stock"));
}

#[test]
fn a_rule_has_its_own_id_its_origin_and_its_statement() {
    let project = Project::installed();
    // An ID is never used twice, even after its rule was removed.
    assert_eq!(problems(&project, &SPEC.replace("- R2 (stock S5", "- R1 (stock S5")), ["duplicate_rule"]);
    assert_eq!(problems(&project, &SPEC.replace("- R3 (transfers S4)", "- R2 (transfers S4)")), ["duplicate_rule"]);
    for broken in ["- R2 A confirmed count replaces the balance.", "- R2 (stock S5)", "- R2 () Text."] {
        assert_eq!(problems(&project, &SPEC.replace(RULE, broken)), ["invalid_rule"], "{broken}");
    }
    assert!(project.human_fails("specs").contains("R2"));
}

#[test]
fn what_reads_as_a_rule_is_checked_whatever_its_markup() {
    let project = Project::installed();
    for other in ["* R1 (x S1) Again.", "  - R1 (x S1) Again.", "1. R1 (x S1) Again.", "- **R1** (x S1) Again.",
                  "## Notes\n\n- R1 (x S1) Again."] {
        assert_eq!(problems(&project, &SPEC.replace(RULE, &format!("{RULE}\n{other}"))), ["invalid_rule"], "{other}");
    }
    for heading in ["## rules", "## Reglas", "### Rules", "## Rules:"] {
        assert!(problems(&project, &SPEC.replace("## Rules", heading)).contains(&"missing_rules".into()), "{heading}");
    }
    assert_eq!(problems(&project, ""), ["missing_rules"]);
    // A detail or a question that names a rule is not a rule.
    let text = SPEC.replace(RULE, &format!("{RULE}\n  - R3 no longer applies here.\n  1. R1 first."));
    assert_eq!(problems(&project, &(text + "- R2: is the limit per warehouse or global?\n")), [""; 0]);
    assert_eq!(project.ok("specs")["specs"][0]["unconfirmed"], 2);
    // A fence that never closes does not hide the rules after it.
    assert_eq!(problems(&project, &SPEC.replace(RULE, &format!("  ```\n{}", RULE.replace("R2", "R1")))), ["duplicate_rule"]);
    let text = SPEC.replace(RULE, &format!("{RULE}\n  ```\n  - R1 (x S1) when an example repeats an ID\n  ```"));
    assert_eq!(problems(&project, &text.replace("(stock S2)", "(stock S2 (second pass))")), [""; 0]);
}

#[test]
fn a_file_that_cannot_be_read_is_reported_without_hiding_the_rest() {
    let project = Project::installed();
    project.put(STOCK, SPEC);
    project.put("pcdd/specs/prices.md", b"## Rules\n\n- R1 (prices S1) Se\xf1al.\n");
    fs::create_dir(project.path("pcdd/specs/dir.md")).unwrap();
    project.link("pcdd/specs/link.md", project.path(STOCK));
    project.link("pcdd/changes/link.md", project.path(STOCK));
    let report = project.fails("specs");
    assert_eq!(field(&report["specs"], "module"), ["stock"]);
    let expected = ["dir", "link", "prices"].map(|name| {
        let file = format!("pcdd/specs/{name}.md");
        json!({"file": file, "problem": "unreadable", "detail": file})
    });
    assert_eq!(report["problems"], json!(expected));
    assert!(project.ok("doctor")["warnings"].to_string().contains("Living specs have problems; run pcdd specs"));
}

#[test]
fn a_change_cannot_point_to_a_rule_that_does_not_exist() {
    let project = Project::installed();
    project.put(STOCK, SPEC);
    change(&project, "good", "- S1 Changes stock R2 and recalls the removed stock R3. Mentions orders R9 and livestock R8.\n\n\
                              ```\nAn example names stock R50.\n```");
    assert_eq!(project.ok("specs")["problems"], json!([]));
    change(&project, "bad", "- S1 Changes stock R9.");
    let broken = json!([{"file": "pcdd/changes/bad.md", "problem": "broken_reference", "detail": "stock R9"}]);
    assert_eq!(project.fails("specs")["problems"], broken);
    assert_eq!(project.ok("doctor")["warnings"],
               json!(["Configure project gate before committing", "Living specs have problems; run pcdd specs"]));
    assert!(project.human("doctor").contains("pcdd specs"));
    change(&project, "bad", "- S1 Stock R6, **stock** R7, stock R1/R5, stock R1 and R4, stock R2,R16, stock: R13, stock  R10.");
    assert_eq!(field(&project.fails("specs")["problems"], "detail"), [4, 5, 6, 7, 10, 13, 16].map(|rule| format!("stock R{rule}")));
    project.put("pcdd/changes/bad.md", "# bad\n\n## Especificaciones\n\n- S1 Cambia stock R9.\n\n## Tasks\n\n- [x] T1 (S1) Hecho\n\n## Log\n\nstock R77\n");
    assert_eq!(project.fails("specs")["problems"], broken);
}

#[test]
fn an_origin_that_names_no_change_or_no_id_is_a_warning() {
    let project = Project::installed();
    project.put(STOCK, "# stock\n\n## Rules\n\n- R1 (stock S2) One.\n- R2 (stock S9, gone S1) Two.\n\
        - R3 (stock D1, from the old manual) Three.\n- R5 (stock S2, D7) Five.\n\
        - R6 (request: decimal comma, ticket T123, pedido P3, decision D2, iso A4) Six.\n\
        - R7 (stock S6) Seven.\n- R8 (request: export, sprint S3) Eight.\n\n## Removed\n\n- R4 (archived S1) Four.\n");
    // Without change documents there is nothing to compare with: the project may not keep them.
    assert_eq!(project.ok("specs")["warnings"], json!([]));
    change(&project, "stock", "- S2 First.\n- S29 is another one.\n- S5–S7 Three at once.\n\nD1 A decision.");
    let report = project.ok("specs");
    // Free text that only looks like an origin, and an ID inside a range, are not problems. An ID alone
    // belongs to the change named before it.
    assert_eq!(report["warnings"], json!(["R2: stock S9", "R2: gone S1", "R5: stock D7"]
        .map(|detail| json!({"file": STOCK, "warning": "unknown_origin", "detail": detail}))));
    assert_eq!(report["problems"], json!([]));
    assert!(project.human("specs").contains("R2: gone S1"));
}

#[test]
fn a_long_module_is_a_warning_not_a_failure() {
    let project = Project::installed();
    let lines = SPEC.lines().count();
    let warnings = |total: usize| -> Value {
        project.put(STOCK, SPEC.to_owned() + &"\n".repeat(total - lines));
        project.ok("specs")["warnings"].take()
    };
    assert_eq!(warnings(150), json!([]));
    assert_eq!(warnings(151), json!([{"file": STOCK, "warning": "oversized", "detail": "151"}]));
}
