//! The npm package, which runs the PyPI release of the same version through uv, and the release workflows.
use crate::support::*;
use serde_json::{json, Value};
use std::fs;
use std::io::{BufRead, BufReader};
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

fn find(program: &str) -> Option<PathBuf> {
    std::env::split_paths(&std::env::var_os("PATH")?).map(|folder| folder.join(program)).find(|path| path.is_file())
}

fn read(name: &str) -> String {
    fs::read_to_string(source(name)).unwrap()
}

#[test]
fn the_package_is_the_launcher_of_this_version_and_nothing_else() {
    let manifest: Value = serde_json::from_str(&read("npm/package.json")).unwrap();
    // npm refuses "pcdd" because it is too similar to "add".
    assert_eq!(json!([manifest["name"], manifest["version"], manifest["license"], manifest["publishConfig"], manifest["bin"], manifest["files"]]),
               json!(["@pcdd-dev/cli", VERSION, "MIT", {"access": "public"}, {"pcdd": "bin/pcdd.js"}, ["bin/pcdd.js"]]));
    assert_eq!(manifest["repository"]["directory"], "npm");
    assert!(manifest.get("dependencies").is_none() && manifest.get("scripts").is_none()); // No install hooks.
    assert_eq!(read("npm/LICENSE"), read("LICENSE"));
    assert!(read("npm/bin/pcdd.js").starts_with("#!/usr/bin/env node\n"));
    assert_ne!(fs::metadata(source("npm/bin/pcdd.js")).unwrap().permissions().mode() & 0o111, 0);
    if let Some(npm) = find("npm") {
        let packed = Command::new(npm).args(["pack", "--dry-run", "--json"]).current_dir(source("npm")).output().unwrap();
        let mut files = field(&serde_json::from_slice::<Value>(&packed.stdout).unwrap()[0]["files"], "path");
        files.sort();
        assert_eq!(files, ["LICENSE", "README.md", "bin/pcdd.js", "package.json"]);
    }
}

/// The launcher with only node on PATH, and a home without uv; None without node.
fn launcher() -> Option<(Project, impl Fn(&[&str]) -> Command)> {
    let node = find("node")?;
    let project = Project::empty();
    let (bin, home) = (project.beside("bin"), project.beside("home"));
    fs::create_dir(&bin).unwrap();
    fs::create_dir(&home).unwrap();
    std::os::unix::fs::symlink(&node, bin.join("node")).unwrap();
    Some((project, move |args: &[&str]| {
        let mut command = Command::new(&node);
        command.arg(source("npm/bin/pcdd.js")).args(args).env_clear().env("PATH", &bin).env("HOME", &home);
        command
    }))
}

fn fake_uv(folder: &Path, script: &str) {
    fs::create_dir_all(folder).unwrap();
    fs::write(folder.join("uv"), format!("#!/bin/sh\n{script}\n")).unwrap();
    chmod(&folder.join("uv"), 0o755);
}

#[test]
fn it_runs_pcdd_through_uv_with_the_same_arguments_and_exit_code() {
    let Some((project, run)) = launcher() else { return };
    // Without uv it says how to install it.
    let ran = Ran::from(run(&["init"]).output().unwrap());
    assert_eq!((ran.code, &*ran.out), (127, ""));
    for part in ["https://docs.astral.sh/uv/", "curl -fsSL https://pcdd.dev/install.sh | sh", "npx @pcdd-dev/cli"] {
        assert!(ran.err.contains(part), "{part}");
    }
    // Installed, but not yet on PATH.
    fake_uv(&project.beside("home/.local/bin"), "printf '%s|' \"$@\"");
    let ran = Ran::from(run(&["--version"]).output().unwrap());
    assert_eq!((ran.code, ran.out), (0, format!("tool|run|pcdd@{VERSION}|--version|")));
    fake_uv(&project.beside("bin"), "printf '%s|' \"$@\"; exit 3");
    let ran = Ran::from(run(&["init", "--lang", "es", "a b"]).output().unwrap());
    assert_eq!((ran.code, ran.out), (3, format!("tool|run|pcdd@{VERSION}|init|--lang|es|a b|")));
}

#[test]
fn it_forwards_a_termination_and_waits_for_uv_to_finish() {
    let Some((project, run)) = launcher() else { return };
    let marker = project.beside("cleaned");
    // Bounded, so a regression cannot leave it running.
    fake_uv(&project.beside("bin"), &format!("trap '/bin/sleep 0.3; echo done > \"{}\"; exit 143' TERM\necho ready\ni=0\n\
                                              while [ $i -lt 60 ]; do /bin/sleep 0.05; i=$((i+1)); done", marker.display()));
    let mut child = run(&[]).stdout(Stdio::piped()).spawn().unwrap();
    let mut line = String::new();
    BufReader::new(child.stdout.take().unwrap()).read_line(&mut line).unwrap();
    assert_eq!(line, "ready\n");
    unsafe { libc::kill(child.id() as i32, libc::SIGTERM) };
    let status = child.wait().unwrap();
    assert!(marker.exists(), "the launcher ended before uv finished");
    assert!(matches!(status.code(), Some(143) | None), "{status}");
}

#[test]
fn a_tag_publishes_everywhere_without_tokens() {
    let (publish, build) = (read(".github/workflows/publish.yml"), read(".github/workflows/build.yml"));
    let job = |name: &str| publish.split_once(&format!("\n  {name}:\n")).unwrap_or_else(|| panic!("{name}")).1;
    assert!(job("publish").trim_start().starts_with("needs: build"));
    // The launcher and the installer need the PyPI release first.
    assert!(job("release").trim_start().starts_with("needs: publish\n") && job("publish-npm").trim_start().starts_with("needs: publish\n"));
    assert!(job("publish-npm").contains("id-token: write") && job("publish-npm").contains("run: npm publish"));
    for target in ["x86_64-unknown-linux-musl", "aarch64-unknown-linux-musl", "aarch64-apple-darwin", "x86_64-apple-darwin", "x86_64-pc-windows-msvc"] {
        assert!(build.contains(target), "{target}");
    }
    for workflow in [&publish, &build] {
        assert!(workflow.contains("permissions:\n  contents: read") && !workflow.contains("secrets."));
        for line in workflow.lines().filter(|line| line.contains("uses:") && !line.contains("uses: ./")) {
            let (_, pinned) = line.split_once('@').unwrap();
            let (commit, version) = pinned.split_once(" # v").unwrap();
            assert!(commit.len() == 40 && commit.bytes().all(|byte| byte.is_ascii_hexdigit()) && !version.is_empty(), "{line}");
        }
    }
}
