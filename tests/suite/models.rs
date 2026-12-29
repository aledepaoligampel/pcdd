//! The optional model of the reviewer of medium-risk changes, which only Claude Code gets.
use crate::experience::shows;
use crate::support::*;
use serde_json::{json, Value};

const AGENT: &str = ".claude/agents/pcdd-reviewer.md";

fn choose(project: &Project, model: &str) {
    project.config(json!({"gate": ["true"], "models": {"claude": {"review_medium": model}}}));
}

#[test]
fn the_reviewer_follows_the_settings_and_every_step_can_be_undone() {
    let project = Project::installed();
    let plain = project.content();
    assert!(!plain.contains_key(AGENT));
    assert_eq!(project.ok("doctor")["models"], json!({}));
    choose(&project, "sonnet");
    let report = project.ok("doctor");
    assert!(report["models"] == json!({}) && report["warnings"].to_string().contains("run pcdd update"), "{report}");
    let before = project.content();
    let plan = project.ok("update --dry-run");
    assert_eq!((&plan["actions"]["create"], &plan["actions"]["remove"]), (&json!([AGENT]), &json!([])));
    assert_eq!(project.content(), before);
    project.ok("update");
    let sonnet = project.content();
    let agent = project.text(AGENT);
    assert!(agent.starts_with("---\nname: pcdd-reviewer\n") && agent.contains("\nmodel: sonnet\n"), "{agent}");
    let report = project.ok("doctor");
    assert_eq!((&report["models"], &report["warnings"]), (&json!({"claude": {"review_medium": "sonnet"}}), &json!([])));
    // Another model.
    choose(&project, "claude-opus-5-6");
    assert!(project.ok("doctor")["warnings"].to_string().contains("run pcdd update"));
    assert_eq!(project.ok("update")["actions"]["update"], json!([AGENT, ".pcdd/installation.json"]));
    assert!(project.text(AGENT).contains("\nmodel: claude-opus-5-6\n"));
    project.ok("rollback");
    assert_eq!(project.bytes(AGENT), sonnet[AGENT]);
    // Without the setting the file goes away, and nothing else is left of it.
    project.put(".pcdd/config.json", &plain[".pcdd/config.json"]);
    assert_eq!(project.ok("update --dry-run")["actions"]["remove"], json!([AGENT]));
    assert!(project.exists(AGENT));
    project.ok("update");
    assert_eq!(project.content(), plain);
    let journal = project.bytes(".pcdd/last-update.json");
    project.ok("rollback");
    assert_eq!(project.bytes(AGENT), sonnet[AGENT]);
    project.ok("update");
    // The same removal, interrupted before it deleted the file.
    project.put(AGENT, &sonnet[AGENT]);
    project.put(".pcdd/pending.json", journal);
    project.fails("doctor");
    project.ok("recover");
    assert_eq!((project.bytes(AGENT), project.bytes(".pcdd/installation.json")),
               (sonnet[AGENT].clone(), sonnet[".pcdd/installation.json"].clone()));
}

#[test]
fn a_reviewer_that_is_not_pcdd_s_is_never_touched() {
    let project = Project::installed();
    project.put(AGENT, "mine");
    project.ok("update");
    choose(&project, "sonnet");
    assert!(project.refuses("update").contains(AGENT));
    project.remove(AGENT);
    project.ok("update");
    project.put(AGENT, project.text(AGENT) + "edited");
    project.refuses("update");
    project.config(json!({"gate": ["true"]}));
    project.refuses("update");
    assert!(project.text(AGENT).ends_with("edited"));
}

#[test]
fn a_model_setting_that_cannot_work_is_an_error_without_writes() {
    let project = Project::installed();
    let with = |models: Value| project.config(json!({"gate": ["true"], "models": models}));
    for models in [json!([]), json!({"codex": {"review_medium": "x"}}), json!({"claude": "sonnet"}), json!({"claude": {"review_high": "opus"}}),
                   json!({"claude": {"review_medium": ""}}), json!({"claude": {"review_medium": 5}}), json!({"claude": {"review_medium": "a b"}}),
                   json!({"claude": {"review_medium": "a\ntools: Bash"}}), json!({"claude": {"review_medium": "a:"}}),
                   json!({"claude": {"review_medium": "[a]"}})] {
        with(models);
        for command in ["update", "doctor", "risk"] {
            project.refuses(command);
        }
    }
    for model in ["us.anthropic.claude-sonnet-5-6-v1:0", "claude-opus-5-6[1m]"] {
        choose(&project, model);
        project.ok("update");
        assert_eq!(project.ok("doctor")["models"]["claude"]["review_medium"], model);
    }
    // An installation without Claude Code has nowhere to put it.
    let project = Project::empty();
    project.ok("init --adapters codex");
    choose(&project, "sonnet");
    assert!(project.refuses("update").contains("claude"));
}

#[test]
fn a_person_reads_the_model_of_the_reviewer() {
    let project = Project::installed();
    choose(&project, "sonnet");
    assert!(shows(&project.human("doctor"), "models_warning"));
    assert!(project.human("update").contains(&format!("Create  {AGENT}")));
    let text = project.human("doctor");
    assert!(text.contains("sonnet") && !shows(&text, "models_warning"), "{text}");
    project.config(json!({"gate": ["true"]}));
    assert!(project.human("update").contains(&format!("Remove  {AGENT}")));
}
