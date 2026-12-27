//! init, update, rollback, recover and doctor, and the installations that earlier releases left.
use crate::support::*;
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};
use std::fs;

#[test]
fn a_preview_writes_nothing_and_a_second_init_changes_nothing() {
    let project = Project::empty();
    project.ok("init --dry-run");
    assert!(project.snapshot().is_empty());
    project.ok("init");
    let before = project.snapshot();
    project.ok("init");
    assert_eq!(project.snapshot(), before);
    let report = project.ok("doctor");
    assert_eq!(report["adapters"], json!(["codex", "claude"]));
    assert_ne!(report["warnings"], json!([]));
}

#[test]
fn a_record_with_the_wrong_shape_is_an_error_without_writes() {
    let project = Project::installed();
    for (name, command) in [(".pcdd/config.json", "update --dry-run"), (".pcdd/installation.json", "doctor"),
                            (".pcdd/last-update.json", "rollback")] {
        let original = project.bytes(name);
        for value in ["[1]", "\"invalid\"", "1", "true"] {
            project.put(name, value);
            project.refuses(command);
        }
        project.put(name, original);
    }
}

#[test]
fn the_user_s_instructions_and_settings_are_kept() {
    let project = Project::empty();
    let original = "# Project\r\n\r\nKeep this exactly.\r\n";
    project.put("AGENTS.md", original);
    project.put("CLAUDE.md", "My Claude instructions");
    project.ok("init");
    assert!(project.text("AGENTS.md").starts_with(original));
    project.put("AGENTS.md", project.text("AGENTS.md") + "\nCustomer addition\n");
    project.put(".pcdd/config.json", r#"{"schema":1,"gate":["custom test"],"custom":true}"#);
    let before = project.snapshot();
    project.ok("update");
    assert_eq!(project.snapshot(), before);
}

#[test]
fn a_managed_file_that_was_edited_is_never_overwritten() {
    let project = Project::installed();
    project.put(".pcdd/core.md", "My customization");
    project.refuses("update");
    project.fails("doctor");
}

#[test]
fn what_pcdd_did_not_install_is_not_adopted() {
    // Not even when its content is the one that would be written.
    let project = Project::empty();
    let name = ".agents/skills/pcdd-work/SKILL.md";
    project.put(name, skill("pcdd-work"));
    for command in ["init --dry-run", "init"] {
        assert!(project.refuses(command).contains("Unowned file"));
    }
    project.remove(name);
    let outside = project.beside("outside");
    fs::write(&outside, "Customer content").unwrap();
    for link in [name, "AGENTS.md"] {
        project.link(link, &outside);
        project.refuses("init --dry-run");
        project.refuses("init");
        assert!(project.path(link).is_symlink());
        project.remove(link);
    }
    assert_eq!(fs::read_to_string(outside).unwrap(), "Customer content");
}

#[test]
fn broken_markers_and_names_that_leave_the_folder_fail() {
    let project = Project::empty();
    project.put("AGENTS.md", "<!-- pcdd:begin -->\nmissing end");
    project.refuses("init");
    project.remove("AGENTS.md");
    project.ok("init");
    project.refuses("new ../outside");
}

#[test]
fn rollback_keeps_the_changes_and_refuses_later_edits() {
    let project = Project::empty();
    project.put("AGENTS.md", "Original");
    project.ok("init");
    assert!(project.text("AGENTS.md").starts_with("Original\n<!-- pcdd:begin -->\n"));
    project.ok("new example");
    project.ok("rollback");
    assert_eq!(project.text("AGENTS.md"), "Original");
    assert!(project.exists("pcdd/changes/example.md"));
    project.ok("init");
    project.put("AGENTS.md", project.text("AGENTS.md") + "\nLater edit");
    project.refuses("rollback");
}

#[test]
fn a_transaction_left_half_done_is_recovered() {
    let project = Project::installed();
    project.put(".pcdd/pending.json", project.bytes(".pcdd/last-update.json"));
    project.remove("CLAUDE.md"); // Interrupted before one file was written.
    project.fails("doctor");
    project.fails("update");
    project.ok("recover");
    assert!(!project.exists("AGENTS.md") && !project.exists(".pcdd/pending.json"));
}

#[test]
fn a_forged_record_cannot_write_elsewhere() {
    let project = Project::installed();
    project.put("private.txt", "Private");
    project.put(".pcdd/pending.json", json!({"private.txt": {"before": null, "after": "UHJpdmF0ZQ=="}}).to_string());
    project.refuses("recover");
}

#[test]
fn a_lock_stops_writes_and_doctor_reports_it() {
    let project = Project::installed();
    project.put(".pcdd/lock", "other-process");
    project.refuses("update");
    project.fails("doctor");
}

#[test]
fn a_temporary_file_of_the_user_is_kept() {
    let project = Project::empty();
    project.put(".pcdd/core.md.pcdd-tmp", "User file");
    project.ok("init");
    assert_eq!(project.text(".pcdd/core.md.pcdd-tmp"), "User file");
    project.ok("doctor");
}

#[test]
fn every_destination_is_checked_before_the_first_write() {
    let project = Project::empty();
    fs::create_dir_all(project.path(".pcdd/last-update.json")).unwrap();
    project.refuses("init --dry-run");
    project.refuses("init");
    assert!(!project.exists("AGENTS.md"));
    let project = Project::installed();
    project.put(".pcdd/pending.json", project.bytes(".pcdd/last-update.json"));
    project.remove(".pcdd/last-update.json");
    fs::create_dir(project.path(".pcdd/last-update.json")).unwrap();
    project.refuses("recover");
}

#[test]
fn an_installation_without_its_settings_is_not_updated() {
    let project = Project::installed();
    project.remove(".pcdd/config.json");
    project.refuses("update");
}

#[test]
fn each_selection_of_agents_installs_its_files_and_shares_the_common_ones() {
    for selected in ["codex", "claude", "antigravity", "codex,claude", "codex,antigravity", "claude,antigravity",
                     "codex,claude,antigravity"] {
        let project = Project::empty();
        let init = format!("init --adapters {selected}");
        project.ok(&*format!("{init} --dry-run"));
        assert!(project.snapshot().is_empty());
        project.ok(&*init);
        let report = project.ok("doctor");
        assert_eq!(report["adapters"], json!(selected.split(',').collect::<Vec<_>>()));
        assert_eq!(report["installed"], VERSION);
        let claude = selected.contains("claude");
        for (folder, enabled) in [(".agents", selected != "claude"), (".claude", claude)] {
            for name in SKILLS {
                let path = format!("{folder}/skills/{name}/SKILL.md");
                assert_eq!(project.exists(&path), enabled, "{selected}: {path}");
                assert!(!enabled || project.bytes(&path) == skill(name));
            }
        }
        assert_eq!(project.exists("CLAUDE.md"), claude);
        let manifest = project.json(".pcdd/installation.json");
        let listed: BTreeSet<String> = manifest["files"].as_object().unwrap().keys().cloned().collect();
        let mut found: BTreeSet<String> = project.content().into_keys().collect();
        assert!(found.remove(".pcdd/config.json") && found.remove(".pcdd/installation.json"));
        assert_eq!(listed, found);
        assert_eq!(project.text("AGENTS.md").matches("<!-- pcdd:begin -->").count(), 1);
        let before = project.snapshot();
        assert_eq!(project.ok(&*init)["files"], json!([]));
        assert_eq!(project.ok("update")["files"], json!([]));
        assert_eq!(project.snapshot(), before);
    }
}

#[test]
fn an_update_changes_the_instructions_and_rollback_brings_them_back() {
    let project = Project::empty();
    project.put("AGENTS.md", "Own instructions\r\n");
    project.ok("init --adapters codex,antigravity");
    let current = project.bytes(".pcdd/core.md");
    project.put(".pcdd/config.json", r#"{"schema":1,"gate":["make ready"],"custom":42}"#);
    project.ok("new example");
    project.with_older_core();
    let before = project.content();
    project.ok("update --dry-run");
    assert_eq!(project.content(), before);
    project.ok("update");
    project.ok("doctor");
    assert_eq!(project.bytes(".pcdd/core.md"), current);
    for name in [".pcdd/config.json", "AGENTS.md"] {
        assert_eq!(project.bytes(name), before[name]);
    }
    let journal = project.bytes(".pcdd/last-update.json");
    project.ok("rollback");
    assert_eq!(project.content(), before);
    project.ok("doctor");
    // The same update, interrupted after some of its files.
    project.ok("update");
    project.put(".pcdd/core.md", &before[".pcdd/core.md"]);
    project.put(".pcdd/pending.json", journal);
    project.fails("doctor");
    project.ok("recover");
    assert_eq!(project.content(), before);
    project.ok("doctor");
}

/// An installation of a release from before the specs skill.
fn installed_by(project: &Project, version: &str) {
    project.manifest(|manifest| {
        manifest["version"] = json!(version);
        manifest["files"].as_object_mut().unwrap().retain(|name, _| !name.contains("/pcdd-specs/"));
    });
    for folder in [".agents", ".claude"] {
        let _ = fs::remove_dir_all(project.path(&format!("{folder}/skills/pcdd-specs")));
    }
}

#[test]
fn releases_without_the_specs_skill_get_it_and_can_go_back() {
    for (version, selection) in [("0.3.0", "codex,claude"), ("0.4.0", "codex,antigravity"), ("0.4.0", "claude"),
                                 ("0.7.0", "codex,claude")] {
        let project = Project::empty();
        project.ok(&*format!("init --adapters {selection}"));
        project.ok("new example");
        installed_by(&project, version);
        let before = project.content();
        assert_eq!(project.ok("doctor")["installed"], version);
        project.ok("status example");
        let mut created: Vec<String> = serde_json::from_value(project.ok("update --dry-run")["actions"]["create"].take()).unwrap();
        created.sort();
        let folders = [(".agents", selection != "claude"), (".claude", selection.contains("claude"))];
        let expected: Vec<String> = folders.iter().filter(|(_, enabled)| *enabled)
            .map(|(folder, _)| format!("{folder}/skills/pcdd-specs/SKILL.md")).collect();
        assert_eq!(created, expected);
        assert_eq!(project.content(), before);
        project.ok("update");
        let report = project.ok("doctor");
        assert_eq!((&report["installed"], &report["adapters"]), (&json!(VERSION), &json!(selection.split(',').collect::<Vec<_>>())));
        project.ok("rollback");
        assert_eq!(project.content(), before);
        assert_eq!(project.ok("doctor")["installed"], version);
    }
    // A file of the user where the new skill's folder must go.
    let project = Project::installed();
    installed_by(&project, "0.7.0");
    project.put(".claude/skills/pcdd-specs", "mine");
    assert!(project.refuses("update").contains("Unowned file"));
}

/// The public format of the first releases, written by hand: two skills, and their own inventory.
fn first_release(version: &str, adapters: &[&str]) -> (Project, BTreeMap<String, Vec<u8>>) {
    let project = Project::empty();
    let mut files: BTreeMap<String, Vec<u8>> = BTreeMap::new();
    files.insert(".pcdd/core.md".into(), b"Previous core\n".to_vec());
    files.insert("AGENTS.md".into(), b"<!-- pcdd:begin -->\nPrevious bridge\n<!-- pcdd:end -->".to_vec());
    for adapter in adapters {
        let folder = if *adapter == "codex" { ".agents" } else { ".claude" };
        for name in ["pcdd-work", "pcdd-review"] {
            files.insert(format!("{folder}/skills/{name}/SKILL.md"), b"Previous skill\n".to_vec());
        }
    }
    if adapters.contains(&"claude") {
        files.insert("CLAUDE.md".into(), b"<!-- pcdd:begin -->\nPrevious Claude bridge\n<!-- pcdd:end -->".to_vec());
    }
    let hashes: BTreeMap<&String, String> = files.iter().map(|(name, data)| (name, sha256(data))).collect();
    let manifest = json!({"schema": 1, "version": version, "adapters": adapters, "files": hashes}).to_string();
    files.insert(".pcdd/installation.json".into(), manifest.into_bytes());
    files.insert(".pcdd/config.json".into(), br#"{"schema":1,"gate":["make ready"],"custom":42}"#.to_vec());
    files.insert("pcdd/changes/existing.md".into(), "## Tasks\n- [ ] T1 (S1) Continuar\n\n## Log\n«sí»\n".into());
    files.insert(".agents/skills/git-commit/SKILL.md".into(), b"My existing commit skill\n".to_vec());
    for (name, data) in &files {
        project.put(name, data);
    }
    (project, files)
}

#[test]
fn the_first_releases_update_keep_the_user_s_files_and_can_go_back() {
    for version in ["0.1.0", "0.2.0"] {
        for adapters in [&["codex"][..], &["claude"], &["codex", "claude"]] {
            let (project, before) = first_release(version, adapters);
            project.ok("doctor");
            let created = project.ok("update --dry-run")["actions"]["create"].to_string();
            assert_eq!(project.snapshot(), before);
            let folder = if adapters.contains(&"codex") { ".agents" } else { ".claude" };
            assert!(created.contains(&format!("{folder}/skills/pcdd-commit/SKILL.md")));
            project.ok("update");
            project.ok("doctor");
            for name in [".pcdd/config.json", "pcdd/changes/existing.md", ".agents/skills/git-commit/SKILL.md"] {
                assert_eq!(project.bytes(name), before[name]);
            }
            let after = project.snapshot();
            project.ok("update");
            assert_eq!(project.snapshot(), after);
            project.ok("rollback");
            assert_eq!(project.snapshot(), before);
            project.ok("doctor");
        }
    }
}

#[test]
fn an_update_does_not_take_over_a_new_skill_s_path() {
    let (project, _) = first_release("0.2.0", &["codex", "claude"]);
    let name = ".agents/skills/pcdd-commit/SKILL.md";
    project.put(name, skill("pcdd-commit"));
    for command in ["update --dry-run", "update", "init"] {
        assert!(project.refuses(command).contains("Unowned file"));
    }
    project.remove(name);
    project.put("customer.txt", "Customer content");
    project.link(name, project.path("customer.txt"));
    project.refuses("update");
    assert!(project.path(name).is_symlink());
}

#[test]
fn an_inventory_that_hides_missing_files_is_rejected() {
    let project = Project::installed();
    project.manifest(|manifest| manifest["files"].as_object_mut().unwrap().retain(|name, _| !name.contains("/pcdd-commit")));
    for folder in [".agents", ".claude"] {
        for name in ["pcdd-commit", "pcdd-commit-review"] {
            fs::remove_dir_all(project.path(&format!("{folder}/skills/{name}"))).unwrap();
        }
    }
    project.refuses("doctor");
    project.refuses("update");
    let (project, _) = first_release("0.2.0", &["codex", "claude"]);
    project.manifest(|manifest| {
        manifest["files"].as_object_mut().unwrap().remove(".agents/skills/pcdd-work/SKILL.md");
    });
    project.refuses("update");
}

#[test]
fn an_interrupted_update_of_a_first_release_recovers_its_inventory() {
    let (project, before) = first_release("0.2.0", &["codex", "claude"]);
    project.ok("update");
    let (journal, new) = (project.text(".pcdd/last-update.json"), ".claude/skills/pcdd-commit-review/SKILL.md");
    assert!(journal.contains(new));
    // Some destinations still hold what they had.
    project.remove(new);
    project.put(".pcdd/installation.json", &before[".pcdd/installation.json"]);
    project.put(".pcdd/pending.json", journal);
    project.fails("doctor");
    project.ok("recover");
    assert_eq!(project.snapshot(), before);
    project.ok("doctor");
    project.ok("update");
    project.put(".agents/skills/pcdd-commit/SKILL.md", "User edit after the update");
    project.refuses("rollback");
}

#[test]
fn the_selection_of_agents_only_changes_on_purpose() {
    let project = Project::empty();
    project.ok("init --adapters codex");
    for command in ["init", "update"] {
        assert!(project.refuses(&*format!("{command} --adapters codex,antigravity")).contains("Adapter changes"));
    }
    assert_eq!(project.ok("doctor")["adapters"], json!(["codex"]));
    // A release that did not know an agent cannot say that it installed it, nor anyone twice.
    let project = Project::empty();
    project.ok("init --adapters antigravity");
    for (version, adapters) in [("0.1.0", json!(["antigravity"])), ("0.2.0", json!(["antigravity"])), ("0.3.0", json!(["antigravity"])),
                                ("0.4.0", json!(["antigravity", "antigravity"]))] {
        project.manifest(|manifest| {
            manifest["version"] = json!(version);
            manifest["adapters"] = adapters.clone();
        });
        project.refuses("doctor");
        project.refuses("update");
    }
}

#[test]
fn an_installation_of_each_recent_release_updates_and_can_go_back() {
    for version in ["0.8.0", "0.8.1", "0.8.2", "0.9.0", "0.10.0"] {
        let project = Project::installed();
        project.with_older_core();
        project.manifest(|manifest| manifest["version"] = json!(version));
        let before = project.content();
        project.ok("update");
        assert_eq!(project.ok("doctor")["installed"], VERSION, "{version}");
        project.ok("rollback");
        assert_eq!(project.content(), before, "{version}");
    }
}

#[test]
fn help_and_errors_name_every_agent_in_both_languages() {
    let project = Project::empty();
    for lang in ["es", "en"] {
        assert!(project.ok(&*format!("--lang {lang} init --help")).to_string().contains("antigravity"));
        for selected in ["unknown", "antigravity,antigravity", "codex,antigravity,"] {
            assert!(project.refuses(&*format!("--lang {lang} init --adapters {selected}")).contains("antigravity"));
        }
    }
    assert!(project.snapshot().is_empty());
}

#[test]
fn skill_headers_are_plain_yaml() {
    // An unquoted ": " or " #" in a value makes strict clients reject the whole skill.
    for name in SKILLS {
        let text = String::from_utf8(skill(name)).unwrap();
        let header: Vec<(&str, &str)> = text.split("---\n").nth(1).unwrap().lines().map(|line| line.split_once(": ").unwrap()).collect();
        assert_eq!(header.iter().map(|(key, _)| *key).collect::<Vec<_>>(), ["name", "description"]);
        for (_, value) in header {
            assert!(!value.contains(": ") && !value.contains(" #") && !value.starts_with(|first| "[{&*!|>%@\"'".contains(first)), "{name}");
        }
    }
}

#[test]
fn the_time_command_is_gone_and_its_old_records_are_untouched() {
    let project = Project::installed();
    project.ok("new example");
    for content in ["not json", r#"{"schema":1,"seconds":10,"sessions":1,"active":1.0,"incomplete":0}"#] {
        project.put(".pcdd/time/example.json", content);
        let before = project.snapshot();
        project.fails("time status example");
        project.ok("status example");
        project.ok("doctor");
        assert_eq!(project.snapshot(), before);
    }
}

#[test]
fn machine_output_is_compact_ascii_json() {
    let project = Project::installed();
    for args in ["status", "doctor", "--version", "status missing"] {
        // Spaces after separators cost a reader tokens and carry nothing; escapes keep it ASCII.
        let out = project.run(&*format!("--json {args}")).out;
        let value: Value = serde_json::from_str(&out).unwrap();
        assert_eq!(out, value.to_string() + "\n");
        assert!(out.is_ascii());
    }
}
