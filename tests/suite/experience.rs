//! Language, colors, help, errors and what a terminal shows.
use crate::support::*;
use serde_json::{json, Value};
use std::fs;
use std::process::Command;

/// Whether a text shows a message, whatever the values it was filled with.
pub fn shows(text: &str, message: &str) -> bool {
    let messages: Value = serde_json::from_str(include_str!("../../src/pcdd_toolkit/locales/en.json")).unwrap();
    let fixed = regex::Regex::new(r"\{\w+\}").unwrap();
    let mut parts = fixed.split(messages[message].as_str().expect("a message"));
    parts.all(|part| text.contains(part.trim_end()))
}

#[test]
fn the_overview_of_status_is_localized_with_an_ascii_fallback() {
    let project = Project::installed();
    assert!(project.run("status").out.contains("No hay changes activos."));
    project.put("pcdd/changes/example.md", "## Tasks\n- [x] T1 Done\n- [>] T2 Working\n- [!] T3 Waiting\n- [ ] T4 Next\n");
    project.put("pcdd/changes/legacy.md", "# Legacy\n");
    let text = project.run("status").out;
    for part in ["Changes activos", "example  ▰▰▰▱▱▱▱▱▱▱ 1/4  ◐ T2  ✕ T3", "Omitidos", "legacy"] {
        assert!(text.contains(part), "{part}");
    }
    let text = project.human("status");
    assert!(text.contains("Active changes") && text.contains("Skipped"));
    // A terminal whose encoding is not UTF-8.
    let ascii = project.env("LC_ALL", "en_US.ISO8859-1");
    let text = ascii.human("status");
    assert!(text.contains("example  [###-------] 1/4  > T2  ! T3") && !text.contains('?'), "{text}");
    assert!(ascii.human("init --dry-run").contains(">_ pcdd"));
}

#[test]
fn a_preview_for_a_person_is_plain_and_writes_nothing() {
    let project = Project::empty();
    let ran = project.run("init --dry-run").expect(true);
    for part in ["cada cambio, el proceso justo.", "Vista previa", "AGENTS.md"] {
        assert!(ran.out.contains(part), "{part}");
    }
    assert!(!(ran.out + &ran.err).contains('\x1b'));
    assert!(project.snapshot().is_empty());
}

#[test]
fn the_language_comes_from_the_option_the_preference_or_the_system() {
    let project = Project::empty();
    let shown = |project: &Project, args: &str| project.run(args).expect(true).out;
    for args in ["init --dry-run --lang en", "--lang en init --dry-run"] {
        let text = shown(&project, args);
        assert!(text.contains("each change, just enough.") && text.contains("Preview"));
    }
    assert!(shown(&project.env("LC_ALL", "en_US.UTF-8"), "init --dry-run").contains("Preview"));
    assert!(shown(&project.env("LC_ALL", "fr_FR.UTF-8").env("LANG", "en_US.UTF-8"), "init --dry-run").contains("Vista previa"));
    // The preference is kept with the user's other settings, and never in the project.
    let settings = project.at(project.beside("config/pcdd"));
    settings.put("preferences.json", "{\"custom\":42,\"note\":\"español\"}");
    project.ok("language en");
    assert_eq!(settings.json("preferences.json")["custom"], 42);
    assert!(shown(&project, "init --dry-run").contains("Preview"));
    assert!(shown(&project.env("LC_ALL", "C"), "init --dry-run").contains("Preview"));
    assert!(shown(&project, "init --dry-run --lang es").contains("Vista previa"));
    project.ok("language auto");
    assert!(shown(&project, "init --dry-run").contains("Vista previa"));
    project.fails("init --lang fr");
    assert!(project.snapshot().is_empty());
}

#[test]
fn a_preference_that_is_a_link_is_refused_and_its_target_kept() {
    let project = Project::empty();
    let outside = project.beside("own.json");
    fs::write(&outside, r#"{"language":"es"}"#).unwrap();
    project.at(project.beside("config/pcdd")).link("preferences.json", &outside);
    project.fails("language en --lang es");
    assert_eq!(fs::read_to_string(outside).unwrap(), r#"{"language":"es"}"#);
}

#[test]
fn json_is_one_document_that_does_not_depend_on_the_language() {
    let project = Project::empty();
    let report = project.ok("init --dry-run --lang es");
    assert_eq!(project.ok("init --dry-run --lang en"), report);
    assert!(report["files"].is_array() && report["dry_run"] == true);
    assert!(project.ok("--help")["help"].is_string() && project.ok("--version")["version"] == VERSION);
}

#[test]
fn errors_are_localized_and_a_program_can_read_them() {
    let project = Project::empty();
    let ran = project.run("doctor --lang es").expect(false);
    assert!(ran.err.contains("pcdd init") && ran.err.contains("instalación"), "{}", ran.err);
    assert_eq!(project.fails("doctor")["error"]["code"], "conflict");
    // An abbreviation is not guessed.
    for args in ["unknown --lang es", "init --dry-run --la en"] {
        assert_eq!(project.fails(args)["error"]["code"], "arguments");
    }
    project.run("init --dry-run --j").expect(false);
}

#[test]
fn help_is_localized_for_the_program_and_each_command() {
    let project = Project::empty();
    for args in ["--lang es --help", "init --lang es --help"] {
        let text = project.run(args).expect(true).out;
        assert!(text.starts_with("Uso: pcdd ") && text.contains("Opciones") && text.contains("idioma"), "{text}");
    }
    assert!(project.human("--help").contains("Options"));
}

#[test]
fn init_says_what_it_did_and_that_a_second_run_changes_nothing() {
    let project = Project::empty();
    project.put("AGENTS.md", "Personal instructions\n");
    let text = project.run("init").expect(true).out;
    assert!(text.contains("listo") && text.contains("Crear") && text.contains("Actualizar"));
    assert!(project.text("AGENTS.md").starts_with("Personal instructions\n"));
    let text = project.run("init").expect(true).out;
    assert!(text.contains("Sin cambios") && text.contains("Conservar"));
}

#[test]
fn a_terminal_gets_colors_and_an_animation_that_ends_before_the_result() {
    let project = Project::empty().env("TERM", "xterm-256color");
    let (code, text) = project.terminal("init --dry-run");
    assert_eq!(code, 0);
    assert!(text.contains("\x1b[1;36m›_ pcdd\x1b[0m") && text.contains("\x1b[33mVista previa"), "{text}");
    assert!(text.find("\r  | ").unwrap() < text.find("Vista previa").unwrap());
    let (code, text) = project.terminal("doctor");
    assert!(code == 1 && text.contains("\x1b[31mPCDD:") && text.contains("pcdd init"), "{text}");
    let (code, text) = project.terminal("init");
    assert!(code == 0 && text.contains("\x1b[32mPCDD está listo.\x1b[0m"), "{text}");
}

#[test]
fn a_terminal_without_colors_or_a_program_gets_plain_text() {
    let project = Project::empty().env("TERM", "xterm-256color");
    for plain in [project.env("NO_COLOR", ""), project.env("TERM", "dumb")] {
        let (code, text) = plain.terminal("init --dry-run");
        assert!(code == 0 && text.contains("Vista previa") && !text.contains('\x1b') && !text.contains("\r  | "), "{text}");
    }
    let (code, text) = project.terminal("init --dry-run --json");
    let report: Value = serde_json::from_str(&text).unwrap();
    assert_eq!((code, &report["dry_run"]), (0, &json!(true)));
}

#[test]
fn a_person_is_told_the_result_of_each_command() {
    let project = Project::committed();
    #[track_caller]
    fn check(text: String, shown: &[&str], absent: &[&str]) {
        for (messages, expected) in [(shown, true), (absent, false)] {
            for message in messages {
                assert_eq!(shows(&text, message), expected, "{message}\n{text}");
            }
        }
    }
    check(project.human("doctor"), &["healthy", "gate_warning"], &["specs_warning"]);
    check(project.human("new example"), &["change_created"], &[]);
    check(project.human("status example"), &["acceptance"], &[]);
    project.config(json!({"gate": ["exit 3"], "risk": {"high": ["pay/**"]}}));
    let text = project.human_fails("gate");
    assert!(shows(&text, "gate_failed") && text.contains("exit 3 (exit code 3)"), "{text}");
    project.commit();
    project.put("pay/total.txt", "x");
    let text = project.human("risk");
    assert!(text.contains("Minimum risk: high") && text.contains("  pay/total.txt"), "{text}");
    check(text, &["review_none", "review_due"], &["risk_rules_changed"]);
    project.config(json!({"gate": ["true"]}));
    check(project.human("risk"), &["risk_rules_changed"], &[]);
    check(project.human("gate"), &["gate_passed"], &["gate_failed"]);
}

#[test]
fn the_project_is_the_current_folder_or_a_path_relative_to_it() {
    let project = Project::installed();
    for (folder, args) in [(".", &["doctor", "--json"][..]), ("pcdd", &["--project", "..", "doctor", "--json"]), (".pcdd", &["--project", ".././", "doctor", "--json"])] {
        fs::create_dir_all(project.path(folder)).unwrap();
        let mut command = Command::new(BIN);
        project.apply(&mut command);
        let ran = Ran::from(command.args(args).current_dir(project.path(folder)).output().unwrap()).expect(true);
        assert_eq!(ran.json()["installed"], VERSION, "{folder}");
    }
    // The last one given counts.
    assert!(project.error("--project missing status").contains("does not exist"));
}

#[test]
fn a_value_may_have_spaces_or_be_a_negative_number() {
    let project = Project::committed();
    let spaced = project.at(project.beside("a project"));
    let mut command = Command::new(BIN);
    project.apply(&mut command);
    let ran = Ran::from(command.arg(format!("--project={}", spaced.root.display())).args(["init", "--adapters=claude"]).output().unwrap());
    ran.expect(true);
    assert!(spaced.exists("CLAUDE.md"));
    assert_eq!(project.fails(["risk", "--base=no such"])["error"]["code"], "conflict");
    project.put("app.txt", "two");
    for (args, note) in [(&["--pass=one reviewer - no defects"][..], "one reviewer - no defects"), (&["--pass", "- two fixed"], "- two fixed"), (&["--pass", "-5"], "-5")] {
        let ran = Ran::from(project.command("review --json").args(args).output().unwrap()).expect(true);
        assert_eq!(ran.json()["note"], note);
    }
    assert_eq!(project.fails("review --pass --change")["error"]["code"], "arguments");
}
