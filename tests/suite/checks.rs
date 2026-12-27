//! gate and risk: what runs, what is reused, what is shown, and the floor of the changed files.
use crate::support::*;
use serde_json::{json, Value};
use std::fs;
use std::io::{BufRead, BufReader, Read};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

const NOISY: &str = "seq 0 2999 | sed 's/^/line /'";

/// A repository whose gate leaves a mark each time it runs.
fn repository() -> Project {
    let project = Project::committed();
    project.config(json!({"gate": [COUNT]}));
    project.commit();
    project
}

/// What two gates in a row answer.
#[track_caller]
fn twice(project: &Project, expected: [&str; 2]) {
    for result in expected {
        assert_eq!(project.ok("gate")["result"], result);
    }
}

/// The output of a failed gate.
#[track_caller]
fn failure(project: &Project, commands: Value) -> String {
    project.config(json!({"gate": commands}));
    project.fails("gate")["output"].as_str().unwrap().to_owned()
}

fn log(report: &Value) -> PathBuf {
    PathBuf::from(report["log"].as_str().expect("a log"))
}

fn logs(folder: &Path) -> Vec<String> {
    let names = fs::read_dir(folder).unwrap().map(|entry| entry.unwrap().file_name().into_string().unwrap());
    names.filter(|name| name.starts_with("pcdd-gate") && name.ends_with(".log")).collect()
}

/// Not a test: it lets this program act as a gate command that needs more than a shell.
#[test]
fn helper() {
    let blocking = |on: bool| unsafe {
        let flags = libc::fcntl(1, libc::F_GETFL);
        libc::fcntl(1, libc::F_SETFL, if on { flags & !libc::O_NONBLOCK } else { flags | libc::O_NONBLOCK });
    };
    match std::env::var("PCDD_TEST_HELPER").as_deref() {
        Ok("flood") => {
            blocking(false);
            let (start, block) = (Instant::now(), b"x\n".repeat(4096));
            while start.elapsed() < Duration::from_millis(1500) {
                unsafe { libc::write(1, block.as_ptr().cast(), block.len()) };
            }
        }
        Ok("leave non-blocking") => blocking(false),
        Ok("is blocking") => {
            println!("\nblocking: {}", unsafe { libc::fcntl(1, libc::F_GETFL) } & libc::O_NONBLOCK == 0);
            std::process::exit(3);
        }
        _ => return,
    }
    std::process::exit(0);
}

fn helper_command(name: &str) -> String {
    format!("PCDD_TEST_HELPER='{name}' '{}' --exact checks::helper --nocapture", std::env::current_exe().unwrap().display())
}

#[test]
fn identical_inputs_run_once_and_changes_run_again() {
    let project = repository();
    twice(&project, ["passed", "reused"]);
    assert_eq!(project.runs(), 1);
    let changes: [&dyn Fn(); 6] = [
        &|| project.put("app.txt", "two"),
        &|| project.put("new.txt", "untracked"),
        &|| fs::rename(project.path("new.txt"), project.path("newer.txt")).unwrap(), // The same content by another name.
        &|| chmod(&project.path("app.txt"), 0o755),
        &|| project.remove("app.txt"),
        &|| project.config(json!({"gate": [COUNT, format!("{COUNT} ")]})),
    ];
    for change in changes {
        change();
        twice(&project, ["passed", "reused"]);
    }
    assert_eq!(project.ok("gate --force")["result"], "passed");
}

#[test]
fn committing_verified_content_and_change_documents_keep_the_result() {
    let project = repository();
    project.put("app.txt", "two");
    assert_eq!(project.ok("gate")["result"], "passed");
    project.ok("new demo");
    project.commit();
    assert_eq!(project.ok("gate")["result"], "reused");
    // Recording or closing a pending review is not a change to verify either.
    project.put("pcdd/reviews.md", "- [!] medium, item 2: demo\n");
    assert_eq!(project.ok("gate")["result"], "reused");
    project.config(json!({"gate": [COUNT], "gate_ignore": []}));
    assert_eq!(project.ok("gate")["result"], "passed");
    project.put("pcdd/changes/demo.md", "## Tasks\n");
    assert_eq!(project.ok("gate")["result"], "passed");
}

#[test]
fn a_result_from_a_later_commit_does_not_cover_an_earlier_base() {
    let project = repository();
    project.put("app.txt", "two");
    project.commit();
    assert_eq!(project.ok("gate")["result"], "passed"); // A gate by differences had nothing to test.
    project.git("reset -q --soft HEAD~1");
    assert_eq!(project.ok("gate")["result"], "passed");
    assert_eq!(project.runs(), 2);
}

#[test]
fn failures_and_inputs_changed_while_running_are_not_kept() {
    let project = repository();
    project.config(json!({"gate": [COUNT, "exit 3", COUNT]}));
    let report = project.fails("gate");
    assert_eq!((&report["result"], &report["commands"][1]["exit_code"]), (&json!("failed"), &json!(3)));
    project.fails("gate");
    assert_eq!(project.runs(), 2); // It stops at the failure, and never reuses it.
    project.config(json!({"gate": [COUNT, format!("echo x >> '{}'", project.path("app.txt").display())]}));
    let report = project.ok("gate");
    assert_eq!((&report["result"], &report["saved"], &report["reason"]), (&json!("passed"), &json!(false), &json!("inputs_changed")));
    assert_eq!(project.ok("gate")["result"], "passed");
}

#[test]
fn declared_inputs_outside_git_invalidate() {
    let project = repository();
    project.put(".gitignore", "local.txt\n");
    project.put("local.txt", "A=1");
    project.config(json!({"gate": [COUNT], "gate_inputs": {"files": ["local.txt"], "env": ["MODE"], "commands": ["cat local.txt"]}}));
    twice(&project, ["passed", "reused"]);
    assert_eq!(project.env("MODE", "ci").ok("gate")["result"], "passed");
    project.put("local.txt", "A=2");
    assert_eq!(project.ok("gate")["result"], "passed");
    project.config(json!({"gate": [COUNT], "gate_inputs": {"commands": ["exit 1"]}}));
    project.error("gate");
}

#[test]
fn what_cannot_be_identified_always_runs() {
    let project = repository();
    let nested = project.at(project.path("nested"));
    nested.git("init -q");
    nested.put("a", "a");
    nested.commit();
    twice(&project, ["passed", "passed"]);
    project.config(json!({"database_gate": [COUNT]}));
    for _ in 0..2 {
        assert_eq!(project.ok("gate --database")["result"], "passed");
    }
    project.error("gate"); // An empty gate is not a pass.
    let plain = Project::installed();
    plain.config(json!({"gate": [COUNT]}));
    let report = plain.ok("gate");
    assert_eq!((&report["result"], &report["saved"], &report["reason"]), (&json!("passed"), &json!(false), &json!("not_identifiable")));
}

#[test]
fn a_captured_gate_shows_only_the_end_of_a_failure_and_keeps_the_rest() {
    let project = repository();
    project.config(json!({"gate": [NOISY]}));
    let ran = project.run("--lang en gate");
    assert_eq!((ran.code, ran.out.lines().count()), (0, 2));
    // Where to look is said before anything runs: a gate that hangs may be killed without a word.
    assert_eq!(ran.err.lines().count(), 1);
    assert!(ran.err.contains("pcdd-gate.log"));
    assert!(ran.out.contains("pcdd-gate.log")); // How many tests ran is one read away, not one more run.
    // What a command writes on both outputs is kept in order, and an earlier command is not mixed in.
    project.config(json!({"gate": ["echo first", format!("{NOISY}; echo the reason >&2; exit 3")]}));
    let ran = project.run("--lang en gate");
    let shown: Vec<&str> = ran.out.lines().collect();
    assert_eq!((ran.code, ran.err.lines().count()), (1, 1));
    assert!(shown.len() < 70 && shown.contains(&"the reason") && shown.contains(&"line 2999") && !shown.contains(&"line 5"));
    let report = project.fails("gate");
    assert_eq!((&report["result"], report["output"].as_str().unwrap().lines().last()), (&json!("failed"), Some("the reason")));
    assert!(project.run("--lang en gate").out.contains(report["log"].as_str().unwrap()));
    let whole = fs::read_to_string(log(&report)).unwrap();
    for line in ["first", "line 0", "the reason"] {
        assert!(whole.lines().any(|found| found == line), "{line}");
    }
    // The log neither changes the content that the gate identifies nor piles up.
    assert_eq!(project.git("status --porcelain"), " M .pcdd/config.json\n");
    assert_eq!(logs(&project.path(".git")), ["pcdd-gate.log"]);
    // One endless line is cut too.
    project.config(json!({"gate": ["head -c 1000000 /dev/zero | tr '\\0' x; exit 1"]}));
    assert!(project.run("--lang en gate").out.len() < 10000);
    // The log of a CI job is read later, on a machine that is gone: everything goes there.
    project.config(json!({"gate": [format!("{NOISY} ")]}));
    assert!(project.env("CI", "true").run("--lang en gate").out.lines().any(|line| line == "line 5"));
}

#[test]
fn without_git_a_failure_is_still_shown_and_its_log_kept_elsewhere() {
    let project = Project::installed();
    let place = project.beside("temporary");
    fs::create_dir(&place).unwrap();
    let project = project.env("TMPDIR", place.to_str().unwrap());
    project.config(json!({"gate": ["echo why; exit 1"]}));
    let report = project.fails("gate");
    assert_eq!((&report["result"], &report["output"]), (&json!("failed"), &json!("why")));
    assert!(log(&report).starts_with(&place));
    assert!(fs::read_to_string(log(&report)).unwrap().contains("why"));
}

#[test]
fn the_end_of_a_failure_survives_progress_lines_and_a_reopened_stderr() {
    let project = repository();
    let progress = "echo REASON; seq 0 19999 | sed 's/^/progress /' | tr '\\n' '\\r'; exit 1";
    let output = failure(&project, json!([progress]));
    assert_eq!(output.split_whitespace().collect::<Vec<_>>(), ["REASON", "progress", "19999"]);
    // Writing to a file by this name empties it on Linux: nothing before it may be lost.
    let output = failure(&project, json!(["echo first", "echo early; echo x > /dev/stderr; echo late > /dev/stderr; exit 1"]));
    assert_eq!(output.lines().collect::<Vec<_>>(), ["early", "x", "late"]);
    assert!(fs::read_to_string(log(&project.fails("gate"))).unwrap().contains("first"));
}

#[test]
fn a_server_that_one_command_leaves_running_serves_the_next_and_holds_nothing() {
    let project = repository();
    let (alive, server) = (project.beside("alive"), project.beside("server.sh"));
    // It ends by itself when the test deletes its folder. The file is never seen empty.
    fs::write(&server, "i=0\nwhile [ $i -lt 1500 ]; do\n  echo server $i\n  echo $i > \"$1.new\" && mv \"$1.new\" \"$1\" || exit\n\
                        \x20 sleep 0.01\n  i=$((i+1))\ndone\n").unwrap();
    let (alive, server) = (alive.display(), server.display());
    let start = format!("sh {server} {alive} 2>/dev/null &");
    project.config(json!({"gate": [start, format!("sleep 1; a=$(cat {alive}); sleep 0.5; test \"$(cat {alive})\" -gt \"$a\"")]}));
    let started = Instant::now();
    assert_eq!(project.ok("gate --force")["result"], "passed");
    // What it writes after the command ended does not push out the reason.
    let output = failure(&project, json!([format!("{start} echo the reason; exit 1")]));
    assert!(output.lines().any(|line| line == "the reason"), "{output}");
    assert!(started.elapsed() < Duration::from_secs(14));
}

#[test]
fn an_output_that_does_not_block_does_not_break_the_gate() {
    let project = repository();
    let flood = helper_command("flood") + " &";
    project.config(json!({"gate": [flood, "sleep 0.1", "sleep 0.1", "sleep 0.1", "sleep 0.1", "sleep 0.1", "exit 3"]}));
    assert_eq!(project.fails("gate")["commands"][6]["exit_code"], 3);
    let output = failure(&project, json!([helper_command("leave non-blocking"), helper_command("is blocking")]));
    assert!(output.ends_with("blocking: true"), "{output}");
}

#[test]
fn what_a_helper_writes_just_after_the_command_ended_is_kept() {
    let project = repository();
    project.config(json!({"gate": ["(sleep 0.3; echo REASON) & exit 1"]}));
    let report = project.fails("gate");
    assert_eq!(report["output"], "REASON");
    assert!(fs::read_to_string(log(&report)).unwrap().contains("REASON\n"));
    // A server that says goodbye at length does not push the reason out.
    let output = failure(&project, json!(["echo REASON; (sleep 0.2; seq 1 500) & exit 1"]));
    let shown: Vec<&str> = output.lines().collect();
    assert_eq!((shown[0], shown[shown.len() - 1], shown.len()), ("REASON", "500", 60));
}

#[test]
fn an_interrupted_gate_keeps_the_log_it_announced() {
    let project = repository();
    project.config(json!({"gate": ["echo EVIDENCE; exec sleep 20"]}));
    let mut child = project.command("--lang en gate").stdout(Stdio::null()).stderr(Stdio::piped()).spawn().unwrap();
    let mut line = String::new();
    let mut stderr = BufReader::new(child.stderr.take().unwrap());
    stderr.read_line(&mut line).unwrap();
    let log = PathBuf::from(line.trim().split_once(": ").unwrap().1);
    let (start, written) = (Instant::now(), || fs::read_to_string(&log).unwrap().lines().any(|line| line == "EVIDENCE"));
    while !written() && start.elapsed() < Duration::from_secs(10) {
        std::thread::sleep(Duration::from_millis(50));
    }
    // As the terminal does with Ctrl+C, but only to the process this test started.
    unsafe { libc::kill(child.id() as i32, libc::SIGINT) };
    child.wait().unwrap();
    assert!(start.elapsed() < Duration::from_secs(15));
    assert!(written());
}

#[test]
fn a_closed_stderr_does_not_stop_the_gate() {
    let project = repository();
    project.config(json!({"gate": ["echo why; exit 1"]}));
    let (reader, writer) = std::io::pipe().unwrap();
    drop(reader);
    let output = project.command("--lang en gate").stderr(writer).output().unwrap();
    assert_eq!((output.status.code(), output.stdout.starts_with(b"why\n")), (Some(1), true));
}

#[test]
fn a_captured_command_that_asks_gets_no_answer_instead_of_waiting() {
    let project = repository();
    project.config(json!({"gate": ["printf 'Continue? '; read a || exit 4"]}));
    let mut child = project.command("--json gate").stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn().unwrap();
    let start = Instant::now();
    while child.try_wait().unwrap().is_none() {
        if start.elapsed() > Duration::from_secs(20) {
            child.kill().unwrap();
            panic!("the gate waits for an answer");
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    let mut out = String::new();
    child.stdout.take().unwrap().read_to_string(&mut out).unwrap();
    let report: Value = serde_json::from_str(&out).unwrap();
    assert_eq!((&report["commands"][0]["exit_code"], &report["output"]), (&json!(4), &json!("Continue? ")));
}

#[test]
fn a_log_that_cannot_grow_does_not_hold_the_gate() {
    let project = repository();
    project.config(json!({"gate": ["seq 1 300000; echo why; exit 1"]}));
    let mut command = Command::new("sh");
    project.apply(&mut command);
    command.args(["-c", "ulimit -f 200; exec \"$0\" --json --project \"$1\" gate", BIN]).arg(&project.root);
    let ran = Ran::from(command.output().unwrap());
    let report = ran.json();
    assert_eq!((report["output"].as_str().unwrap().lines().last(), &report["log"], &*ran.err), (Some("why"), &Value::Null, ""));
}

#[test]
fn the_log_named_is_the_one_of_this_run() {
    let project = repository();
    let flag = project.beside("inner");
    let (flag, root) = (flag.display(), project.root.display());
    let nested = format!("env -u PCDD_GATE '{BIN}' --json --project '{root}' gate");
    project.config(json!({"gate": [format!("test -e {flag} && exit 0; touch {flag}; {nested} >/dev/null; echo outer; exit 1")]}));
    let report = project.fails("gate");
    // Another gate that started later took the place of this one's log.
    assert_eq!((report["output"].as_str().unwrap().lines().last(), &report["log"]), (Some("outer"), &Value::Null));
    // One after another, only the last log is left.
    for word in ["one", "two", "three"] {
        project.config(json!({"gate": [format!("echo {word}; exit 1")]}));
        assert!(fs::read_to_string(log(&project.fails("gate"))).unwrap().contains(word));
        assert_eq!(logs(&project.path(".git")), ["pcdd-gate.log"]);
    }
}

#[test]
fn without_a_place_for_the_log_the_gate_still_runs() {
    if root_user() {
        return;
    }
    let project = repository();
    project.config(json!({"gate": ["echo why; exit 1"]}));
    let locked = project.beside("locked");
    fs::create_dir(&locked).unwrap();
    chmod(&locked, 0o555);
    chmod(&project.path(".git"), 0o555);
    // The temporary folder may also be the project itself, where a log would change what the gate identifies.
    for place in [&locked, &project.root] {
        let ran = project.env("TMPDIR", place.to_str().unwrap()).run("--lang en gate");
        assert_eq!((ran.code, ran.out.lines().next()), (1, Some("why")), "{}", ran.err);
        assert_eq!(logs(&project.root), [""; 0]);
    }
    // And a pass that cannot be saved is still a pass.
    project.config(json!({"gate": [COUNT]}));
    let report = project.ok("gate");
    assert_eq!((&report["result"], &report["reason"]), (&json!("passed"), &json!("not_writable")));
}

#[test]
fn command_output_stays_off_stdout_and_a_nested_gate_is_refused() {
    let project = repository();
    project.config(json!({"gate": ["echo visible"]}));
    let ran = project.env("CI", "true").run("--json gate");
    assert_eq!(ran.json()["result"], "passed");
    assert!(ran.err.contains("visible"));
    project.config(json!({"gate": [format!("'{BIN}' --project '{}' gate", project.root.display())]}));
    assert_eq!(project.fails("gate")["result"], "failed");
}

#[test]
fn the_risk_floor_follows_the_changed_paths() {
    let project = repository();
    let level = || project.ok("risk")["level"].take();
    assert_eq!(level(), Value::Null);
    project.config(json!({"risk": {"medium": ["docs/*.txt"], "high": ["db/migrations/**", "pay"]}}));
    for name in ["db/migrations/0001.sql", "docs/a.txt", "docs/deep/a.txt", "pay/total.py", "payments.py"] {
        project.put(name, name.repeat(20));
    }
    project.commit();
    assert_eq!(level(), "low");
    project.put("payments.py", "x");
    project.put("docs/deep/a.txt", "x");
    assert_eq!(level(), "low");
    project.put("docs/a.txt", "x");
    assert_eq!(level(), "medium");
    fs::rename(project.path("pay/total.py"), project.path("total.py")).unwrap(); // Moved out: it still touches the area.
    let report = project.ok("risk");
    assert_eq!((&report["level"], &report["matches"]["high"]), (&json!("high"), &json!(["pay/total.py"])));
    project.commit();
    assert_eq!(level(), "low");
    assert_eq!(project.ok("risk --base HEAD~1")["level"], "high");
    project.error("risk --base missing");
}

#[test]
fn a_change_cannot_lower_its_own_floor() {
    let project = repository();
    project.config(json!({"risk": {"high": ["pay/**"]}}));
    project.commit();
    project.put("pay/total.py", "x");
    project.config(json!({"risk": {"high": []}}));
    let report = project.ok("risk");
    assert_eq!((&report["level"], &report["rules_changed"]), (&json!("high"), &json!(true)));
}

#[test]
fn hooks_in_a_worktree_see_the_real_content() {
    let project = repository();
    fs::create_dir(project.path("sub")).unwrap();
    project.git("mv .pcdd AGENTS.md CLAUDE.md .agents .claude sub");
    project.put("shared.txt", "ok");
    project.put("sub/db/a.sql", "a");
    project.at(project.path("sub")).config(json!({"gate": ["grep -q ok ../shared.txt"], "risk": {"high": ["db/**"]}}));
    project.commit();
    let folder = project.beside("tree");
    project.git(["worktree", "add", "-q", folder.to_str().unwrap()]);
    let tree = project.at(&folder);
    let hook = tree.at(tree.path("sub")).env("GIT_DIR", tree.git("rev-parse --absolute-git-dir").trim());
    assert_eq!(hook.ok("gate")["result"], "passed");
    tree.put("shared.txt", "bad");
    assert_eq!(hook.fails("gate")["result"], "failed");
    assert_eq!(hook.ok("risk")["level"], "low");
    tree.remove("sub/db/a.sql");
    assert_eq!(hook.ok("risk")["level"], "high");
}

#[test]
fn risk_sees_staged_content_hidden_by_the_files_on_disk() {
    let project = repository();
    let level = || project.ok("risk")["level"].take();
    project.config(json!({"risk": {"high": [" ./db//**"]}}));
    project.put("db/a.sql", "a");
    project.commit();
    project.put("db/a.sql", "b");
    project.git("add -A");
    project.put("db/a.sql", "a");
    assert_eq!(level(), "high");
    project.config(json!({"risk": {"medium": ["./"]}}));
    assert_eq!(level(), "high"); // The base's rules still apply.
    project.commit();
    project.put("app.txt", "two");
    assert_eq!(level(), "medium");
}

#[test]
fn links_are_followed_to_their_content() {
    let project = repository();
    let outside = project.beside("shared.txt");
    fs::write(&outside, "1").unwrap();
    project.link("link", &outside);
    twice(&project, ["passed", "reused"]);
    fs::write(&outside, "2").unwrap();
    assert_eq!(project.ok("gate")["result"], "passed");
    project.put("kept/a", "a");
    project.link("folder", "kept");
    project.link("loop", "loop");
    twice(&project, ["passed", "reused"]);
    project.put(".gitignore", "kept/\n"); // Its files are no longer listed.
    twice(&project, ["passed", "passed"]);
}

#[test]
fn invalid_settings_are_rejected() {
    let project = repository();
    for values in [json!({"gate": ["x"], "gate_inputs": []}), json!({"gate": ["x"], "gate_ignore": "a"}), json!({"gate": [1]}),
                   json!({"risk": {"high": "db"}}), json!({"risk": {"huge": []}}), json!({"risk": {"high": ["db/*.{sql,js}"]}}),
                   json!({"risk": {"high": ["!db"]}}), json!({"gate": ["x"], "gate_inputs": {"files": ["local*"]}})] {
        project.config(values);
        project.error("doctor");
    }
    // Thousands of patterns are valid, and so is a file that Windows tools saved as UTF-16.
    let many: Vec<String> = (0..3000).map(|number| format!("src/**/module{number}/*.ts")).collect();
    project.config(json!({"risk": {"high": many}}));
    project.put("src/a/module2999/x.ts", "x");
    assert_eq!(project.ok("risk")["level"], "high");
    let text = r#"{"schema": 1, "gate": ["echo ñ"], "database_gate": []}"#;
    for (mark, big) in [(&[0xFF, 0xFE][..], false), (&[0xFE, 0xFF], true), (&[], false), (&[], true)] {
        let units = text.encode_utf16().flat_map(|unit| if big { unit.to_be_bytes() } else { unit.to_le_bytes() });
        project.put(".pcdd/config.json", mark.iter().copied().chain(units).collect::<Vec<u8>>());
        assert_eq!(project.ok("gate --force")["commands"][0]["command"], "echo ñ");
    }
}
