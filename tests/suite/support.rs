//! Projects in temporary folders, and the program run on them as a person or an agent would.
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::fs;
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::rc::Rc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

pub const BIN: &str = env!("CARGO_BIN_EXE_pcdd");
pub const VERSION: &str = env!("CARGO_PKG_VERSION");
pub const SKILLS: [&str; 5] = ["pcdd-work", "pcdd-review", "pcdd-commit", "pcdd-commit-review", "pcdd-specs"];
/// A gate command that leaves a mark, outside the project, each time it runs.
pub const COUNT: &str = "printf x >> \"$RUNS\"";

pub fn source(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join(name)
}

pub fn skill(name: &str) -> Vec<u8> {
    fs::read(source("src/pcdd_toolkit/assets/skills").join(name).join("SKILL.md")).unwrap()
}

pub fn chmod(path: &Path, mode: u32) {
    fs::set_permissions(path, fs::Permissions::from_mode(mode)).unwrap();
}

pub fn root_user() -> bool {
    unsafe { libc::geteuid() == 0 }
}

/// Arguments as one text, or as a list when one of them has spaces.
pub trait Args {
    fn list(&self) -> Vec<String>;
}

impl Args for &str {
    fn list(&self) -> Vec<String> {
        self.split_whitespace().map(str::to_owned).collect()
    }
}

impl<const N: usize> Args for [&str; N] {
    fn list(&self) -> Vec<String> {
        self.iter().map(|item| (*item).to_owned()).collect()
    }
}

pub struct Temp(PathBuf);

impl Drop for Temp {
    fn drop(&mut self) {
        if fs::remove_dir_all(&self.0).is_err() {
            let _ = Command::new("chmod").args(["-R", "u+rwx"]).arg(&self.0).stderr(Stdio::null()).status();
            let _ = fs::remove_dir_all(&self.0);
        }
    }
}

pub struct Ran {
    pub code: i32,
    pub out: String,
    pub err: String,
}

impl From<Output> for Ran {
    fn from(output: Output) -> Ran {
        let text = |bytes: Vec<u8>| String::from_utf8(bytes).expect("text");
        Ran { code: output.status.code().unwrap_or(-1), out: text(output.stdout), err: text(output.stderr) }
    }
}

impl Ran {
    pub fn json(&self) -> Value {
        serde_json::from_str(&self.out).unwrap_or_else(|_| panic!("not JSON: {}{}", self.out, self.err))
    }

    #[track_caller]
    pub fn expect(self, passes: bool) -> Ran {
        assert_eq!(self.code == 0, passes, "exit {}\n{}{}", self.code, self.out, self.err);
        self
    }
}

#[derive(Clone)]
pub struct Project {
    temp: Rc<Temp>,
    pub root: PathBuf,
    env: BTreeMap<String, Option<String>>,
}

impl Project {
    /// An empty folder, with the user's own settings out of the way.
    pub fn empty() -> Project {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let name = format!("pcdd-test-{}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed));
        let base = fs::canonicalize(std::env::temp_dir()).unwrap().join(name);
        fs::create_dir(&base).unwrap();
        let mut project = Project { root: base.join("project"), temp: Rc::new(Temp(base)), env: BTreeMap::new() };
        fs::create_dir(&project.root).unwrap();
        for name in ["PCDD_GATE", "CI", "NO_COLOR", "LC_ALL", "LC_MESSAGES", "LC_CTYPE", "LANGUAGE", "GIT_DIR", "GIT_INDEX_FILE"] {
            project.env.insert(name.into(), None);
        }
        let (config, runs) = (project.beside("config"), project.beside("runs"));
        project.env("LANG", "es_AR.UTF-8").env("GIT_CONFIG_GLOBAL", "/dev/null").env("GIT_CONFIG_NOSYSTEM", "1")
            .env("XDG_CONFIG_HOME", config.to_str().unwrap()).env("RUNS", runs.to_str().unwrap())
    }

    pub fn installed() -> Project {
        let project = Project::empty();
        project.ok("init");
        project
    }

    /// A repository with PCDD and one committed file, app.txt.
    pub fn committed() -> Project {
        let project = Project::empty();
        project.git("init -q");
        project.ok("init");
        project.put("app.txt", "one");
        project.commit();
        project
    }

    /// The same project with another value of a variable.
    pub fn env(&self, name: &str, value: &str) -> Project {
        let mut other = self.clone();
        other.env.insert(name.into(), Some(value.into()));
        other
    }

    /// The same settings on another folder, which is created if it is missing.
    pub fn at(&self, root: impl AsRef<Path>) -> Project {
        fs::create_dir_all(root.as_ref()).unwrap();
        Project { root: root.as_ref().to_owned(), ..self.clone() }
    }

    /// A path of the temporary folder, outside the project.
    pub fn beside(&self, name: &str) -> PathBuf {
        self.temp.0.join(name)
    }

    pub fn apply(&self, command: &mut Command) {
        for (name, value) in &self.env {
            match value {
                Some(value) => command.env(name, value),
                None => command.env_remove(name),
            };
        }
        command.current_dir(&self.temp.0);
    }

    pub fn command(&self, args: impl Args) -> Command {
        let mut command = Command::new(BIN);
        self.apply(&mut command);
        command.arg("--project").arg(&self.root).args(args.list()).stdin(Stdio::null());
        command
    }

    pub fn run(&self, args: impl Args) -> Ran {
        self.command(args).output().unwrap().into()
    }

    #[track_caller]
    fn machine(&self, args: impl Args, passes: bool) -> Value {
        let ran = Ran::from(self.command(args).arg("--json").output().unwrap()).expect(passes);
        if !self.env.get("CI").is_some_and(|ci| ci.as_deref() == Some("true")) {
            assert_eq!(ran.err, "", "a program reads one document");
        }
        ran.json()
    }

    #[track_caller]
    pub fn ok(&self, args: impl Args) -> Value {
        self.machine(args, true)
    }

    #[track_caller]
    pub fn fails(&self, args: impl Args) -> Value {
        self.machine(args, false)
    }

    /// The message of an error.
    #[track_caller]
    pub fn error(&self, args: impl Args) -> String {
        self.fails(args)["error"]["message"].as_str().expect("an error").to_owned()
    }

    /// What a person reads, in English.
    #[track_caller]
    pub fn human(&self, args: impl Args) -> String {
        Ran::from(self.command(args).args(["--lang", "en"]).output().unwrap()).expect(true).out
    }

    #[track_caller]
    pub fn human_fails(&self, args: impl Args) -> String {
        let ran = Ran::from(self.command(args).args(["--lang", "en"]).output().unwrap()).expect(false);
        ran.out + &ran.err
    }

    pub fn path(&self, name: &str) -> PathBuf {
        self.root.join(name)
    }

    pub fn put(&self, name: &str, data: impl AsRef<[u8]>) {
        let path = self.path(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, data).unwrap();
    }

    pub fn bytes(&self, name: &str) -> Vec<u8> {
        fs::read(self.path(name)).unwrap_or_else(|error| panic!("{name}: {error}"))
    }

    pub fn text(&self, name: &str) -> String {
        String::from_utf8(self.bytes(name)).unwrap()
    }

    pub fn json(&self, name: &str) -> Value {
        serde_json::from_slice(&self.bytes(name)).unwrap()
    }

    pub fn exists(&self, name: &str) -> bool {
        self.path(name).exists()
    }

    pub fn remove(&self, name: &str) {
        fs::remove_file(self.path(name)).unwrap();
    }

    pub fn link(&self, name: &str, target: impl AsRef<Path>) {
        fs::create_dir_all(self.path(name).parent().unwrap()).unwrap();
        std::os::unix::fs::symlink(target, self.path(name)).unwrap();
    }

    /// Every file and its content, to prove that nothing was written.
    pub fn snapshot(&self) -> BTreeMap<String, Vec<u8>> {
        fn walk(root: &Path, folder: &Path, found: &mut BTreeMap<String, Vec<u8>>) {
            for entry in fs::read_dir(folder).unwrap() {
                let path = entry.unwrap().path();
                if path.is_dir() && !path.is_symlink() {
                    walk(root, &path, found);
                } else if path.is_file() {
                    found.insert(path.strip_prefix(root).unwrap().to_str().unwrap().to_owned(), fs::read(&path).unwrap());
                }
            }
        }
        let mut found = BTreeMap::new();
        walk(&self.root, &self.root, &mut found);
        found
    }

    /// The snapshot without the record of the last update.
    pub fn content(&self) -> BTreeMap<String, Vec<u8>> {
        let mut found = self.snapshot();
        found.remove(".pcdd/last-update.json");
        found
    }

    /// Fails, and leaves every file as it was.
    #[track_caller]
    pub fn refuses(&self, args: impl Args) -> String {
        let before = self.snapshot();
        let message = self.error(args);
        assert_eq!(self.snapshot(), before);
        message
    }

    pub fn git(&self, args: impl Args) -> String {
        let mut command = Command::new("git");
        self.apply(&mut command);
        command.arg("-C").arg(&self.root).args(["-c", "user.name=t", "-c", "user.email=t@example.invalid"]).args(args.list());
        let ran = Ran::from(command.output().unwrap());
        assert_eq!(ran.code, 0, "git {:?}: {}", args.list(), ran.err);
        ran.out
    }

    pub fn commit(&self) {
        self.git("add -A");
        self.git("commit -qm x --allow-empty");
    }

    /// The project's settings: these, and nothing for the rest.
    pub fn config(&self, values: Value) {
        let mut config = json!({"schema": 1, "gate": [], "database_gate": []});
        config.as_object_mut().unwrap().extend(values.as_object().unwrap().clone());
        self.put(".pcdd/config.json", config.to_string());
    }

    pub fn runs(&self) -> usize {
        fs::read(self.beside("runs")).map_or(0, |marks| marks.len())
    }

    /// Changes the installation record as an earlier release would have written it.
    pub fn manifest(&self, change: impl Fn(&mut Value)) {
        let mut manifest = self.json(".pcdd/installation.json");
        change(&mut manifest);
        self.put(".pcdd/installation.json", manifest.to_string());
    }

    /// Leaves the project as a release with other instructions installed it, so an update has work to do.
    pub fn with_older_core(&self) {
        let older = [&self.bytes(".pcdd/core.md")[..], b"\nA rule that is gone.\n"].concat();
        self.put(".pcdd/core.md", &older);
        self.manifest(|manifest| manifest["files"][".pcdd/core.md"] = json!(sha256(&older)));
    }

    /// Runs with a terminal, and returns the exit code and what it showed.
    pub fn terminal(&self, args: impl Args) -> (i32, String) {
        let (mut master, mut slave) = (0, 0);
        let null = std::ptr::null_mut();
        assert_eq!(unsafe { libc::openpty(&mut master, &mut slave, null, null as _, null as _) }, 0);
        let (master, slave) = unsafe { (OwnedFd::from_raw_fd(master), OwnedFd::from_raw_fd(slave)) };
        let side = || Stdio::from(slave.try_clone().unwrap());
        let mut child = self.command(args).stdin(side()).stdout(side()).stderr(side()).spawn().unwrap();
        let (mut output, start) = (Vec::new(), Instant::now());
        loop {
            // This side of the terminal stays open, so nothing is lost when the program ends.
            let mut ready = libc::pollfd { fd: master.as_raw_fd(), events: libc::POLLIN, revents: 0 };
            if unsafe { libc::poll(&mut ready, 1, 50) } > 0 {
                let mut block = [0u8; 4096];
                let count = unsafe { libc::read(master.as_raw_fd(), block.as_mut_ptr().cast(), block.len()) };
                output.extend_from_slice(&block[..count.max(0) as usize]);
            } else if child.try_wait().unwrap().is_some() {
                break;
            }
            if start.elapsed() > Duration::from_secs(10) {
                child.kill().unwrap();
                break;
            }
        }
        // A program that had to be stopped has no exit code.
        (child.wait().unwrap().code().expect("the program did not finish"), String::from_utf8(output).unwrap())
    }
}

pub fn sha256(data: &[u8]) -> String {
    Sha256::digest(data).iter().map(|byte| format!("{byte:02x}")).collect()
}

/// One field of each item of a list.
pub fn field(list: &Value, name: &str) -> Vec<String> {
    list.as_array().unwrap().iter().map(|item| item[name].as_str().unwrap_or("null").to_owned()).collect()
}
