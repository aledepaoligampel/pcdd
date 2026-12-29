//! Installation in a project: managed files, updates that can be undone, and recovery.
use crate::args::Args;
use crate::checks::{reviewer_model, valid_models};
use crate::json::{base64, file_bytes, is_one, loads, truthy, unbase64};
use crate::sys::{at, conflict, digest, find, invalid, is_link, native, realpath, replace, stat, Fail, Res};
use serde_json::{json, Map, Value};
use std::collections::BTreeSet;
use std::path::{Component, Path, PathBuf};

pub const VERSION: &str = env!("CARGO_PKG_VERSION");
const BEGIN: &str = "<!-- pcdd:begin -->";
const END: &str = "<!-- pcdd:end -->";
const INTERNAL: [&str; 2] = [".pcdd/installation.json", ".pcdd/config.json"];
const ADAPTERS: [(&str, &str); 3] = [("codex", ".agents"), ("claude", ".claude"), ("antigravity", ".agents")];
/// Only installed when the project chooses its model.
const REVIEWER: &str = ".claude/agents/pcdd-reviewer.md";
const REVIEWER_TEXT: &str = include_str!("pcdd_toolkit/assets/agents/pcdd-reviewer.md");
const CORE: &[u8] = include_bytes!("pcdd_toolkit/assets/core.md");
pub const CHANGE: &str = include_str!("pcdd_toolkit/assets/change.md");
const SKILLS: [(&str, &[u8]); 5] = [
    ("pcdd-work", include_bytes!("pcdd_toolkit/assets/skills/pcdd-work/SKILL.md")),
    ("pcdd-review", include_bytes!("pcdd_toolkit/assets/skills/pcdd-review/SKILL.md")),
    ("pcdd-commit", include_bytes!("pcdd_toolkit/assets/skills/pcdd-commit/SKILL.md")),
    ("pcdd-commit-review", include_bytes!("pcdd_toolkit/assets/skills/pcdd-commit-review/SKILL.md")),
    ("pcdd-specs", include_bytes!("pcdd_toolkit/assets/skills/pcdd-specs/SKILL.md")),
];

/// How many of the skills each version installed: they were only ever added at the end.
fn skills_of(version: &str) -> Option<usize> {
    match version {
        "0.1.0" | "0.2.0" => Some(2),
        "0.3.0" | "0.4.0" | "0.5.0" | "0.6.0" | "0.6.1" | "0.7.0" => Some(4),
        "0.8.0" | "0.8.1" | "0.8.2" | "0.9.0" | "0.10.0" | VERSION => Some(5),
        _ => None,
    }
}

fn folder_of(adapter: &str) -> Option<&'static str> {
    ADAPTERS.iter().find(|(name, _)| *name == adapter).map(|(_, folder)| *folder)
}

fn skill_path(folder: &str, skill: &str) -> String {
    format!("{folder}/skills/{skill}/SKILL.md")
}

/// Files that the installation owns, without its own records.
fn managed(adapters: &[String], skills: usize) -> BTreeSet<String> {
    let mut paths = BTreeSet::from(["AGENTS.md".to_owned(), ".pcdd/core.md".to_owned()]);
    for adapter in adapters {
        let folder = folder_of(adapter).unwrap_or_default();
        paths.extend(SKILLS[..skills].iter().map(|(skill, _)| skill_path(folder, skill)));
        if adapter == "claude" {
            paths.insert("CLAUDE.md".into());
        }
    }
    paths
}

pub struct Project {
    pub root: PathBuf,
}

/// Removes the lock, also when the operation fails. Ctrl+C waits for it: the writes take moments.
struct Lock(PathBuf);

impl Drop for Lock {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
        interrupts::release();
    }
}

#[cfg(unix)]
pub mod interrupts {
    use std::sync::atomic::{AtomicBool, Ordering};
    static ASKED: AtomicBool = AtomicBool::new(false);

    extern "C" fn note(_: libc::c_int) {
        ASKED.store(true, Ordering::SeqCst);
    }

    pub fn hold() {
        unsafe { libc::signal(libc::SIGINT, note as extern "C" fn(libc::c_int) as libc::sighandler_t) };
    }

    pub fn release() {
        unsafe { libc::signal(libc::SIGINT, libc::SIG_DFL) };
        if ASKED.load(Ordering::SeqCst) {
            std::process::exit(130);
        }
    }

    /// Ctrl+C also reaches Git, and what it did not answer must not be read as an answer.
    pub fn notice(ended: std::process::ExitStatus) {
        if std::os::unix::process::ExitStatusExt::signal(&ended) == Some(libc::SIGINT) {
            ASKED.store(true, Ordering::SeqCst);
        }
    }

    /// Before the first write: whether to stop instead.
    pub fn check() -> crate::sys::Res<()> {
        if ASKED.load(Ordering::SeqCst) { Err(crate::sys::Fail::Exit(130)) } else { Ok(()) }
    }
}

#[cfg(windows)]
pub mod interrupts {
    use std::sync::atomic::{AtomicBool, Ordering};
    static ASKED: AtomicBool = AtomicBool::new(false);
    const STATUS_CONTROL_C_EXIT: i32 = 0xC000013A_u32 as i32;

    type Handler = unsafe extern "system" fn(u32) -> i32;

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn SetConsoleCtrlHandler(handler: Option<Handler>, add: i32) -> i32;
    }

    /// Ctrl+C and Ctrl+Break are 0 and 1; closing the window does not wait.
    unsafe extern "system" fn note(event: u32) -> i32 {
        if event > 1 {
            return 0;
        }
        ASKED.store(true, Ordering::SeqCst);
        1
    }

    pub fn hold() {
        unsafe { SetConsoleCtrlHandler(Some(note), 1) };
    }

    pub fn release() {
        unsafe { SetConsoleCtrlHandler(Some(note), 0) };
        if ASKED.load(Ordering::SeqCst) {
            std::process::exit(130);
        }
    }

    pub fn notice(ended: std::process::ExitStatus) {
        if ended.code() == Some(STATUS_CONTROL_C_EXIT) {
            ASKED.store(true, Ordering::SeqCst);
        }
    }

    pub fn check() -> crate::sys::Res<()> {
        if ASKED.load(Ordering::SeqCst) { Err(crate::sys::Fail::Exit(130)) } else { Ok(()) }
    }
}

impl Project {
    pub fn new(root: &str) -> Res<Project> {
        let root = realpath(Path::new(&native(root)));
        if !root.is_dir() {
            return conflict("Project directory does not exist");
        }
        Ok(Project { root })
    }

    pub fn path(&self, name: &str) -> Res<PathBuf> {
        let mut path = self.root.clone();
        for part in Path::new(&native(name)).components() {
            match part {
                Component::Normal(part) => path.push(part),
                Component::CurDir => continue,
                _ => return conflict(format!("Unsafe path: {name}")),
            }
            if is_link(&path)? {
                return conflict(format!("Symlink is not managed: {name}"));
            }
        }
        Ok(path)
    }

    pub fn read(&self, name: &str) -> Res<Option<Vec<u8>>> {
        let path = self.path(name)?;
        match stat(&path, true)? {
            None => Ok(None),
            Some(found) if found.is_file() => at(std::fs::read(&path), &path).map(Some),
            Some(_) => conflict(format!("Expected regular file: {name}")),
        }
    }

    pub fn load(&self, name: &str) -> Res<Option<Value>> {
        match self.read(name)?.filter(|data| !data.is_empty()) {
            None => Ok(None),
            Some(data) => match loads(&data)? {
                Value::Null => Ok(None),
                value @ Value::Object(_) => Ok(Some(value)),
                _ => conflict(format!("Expected JSON object: {name}")),
            },
        }
    }

    pub fn write(&self, name: &str, data: Option<&[u8]>) -> Res<()> {
        let path = self.path(name)?;
        let Some(data) = data else {
            return match std::fs::remove_file(&path) {
                Err(error) if error.kind() != std::io::ErrorKind::NotFound => at(Err(error), &path),
                _ => Ok(()),
            };
        };
        let folder = path.parent().expect("it is inside the project");
        at(std::fs::create_dir_all(folder), folder)?;
        replace(&path, ".pcdd-write-", data, true)
    }

    pub fn locked<T>(&self, work: impl FnOnce() -> Res<T>) -> Res<T> {
        let path = self.path(".pcdd/lock")?;
        let folder = path.parent().expect("it is inside the project");
        at(std::fs::create_dir_all(folder), folder)?;
        interrupts::hold();
        let mut file = match std::fs::OpenOptions::new().write(true).create_new(true).open(&path) {
            Ok(file) => file,
            Err(error) => {
                interrupts::release();
                if error.kind() == std::io::ErrorKind::AlreadyExists {
                    return conflict("Another operation or interrupted process owns .pcdd/lock; \
                                     verify it is stopped before removing that lock");
                }
                return at(Err(error), &path);
            }
        };
        let _lock = Lock(path.clone());
        at(std::io::Write::write_all(&mut file, std::process::id().to_string().as_bytes()), &path)?;
        drop(file);
        work()
    }

    pub fn pending(&self) -> Res<()> {
        match self.read(".pcdd/pending.json")? {
            Some(data) if !data.is_empty() => conflict("Interrupted transaction: run recover before writing"),
            _ => Ok(()),
        }
    }

    fn transaction(&self, changes: &[(String, Option<Vec<u8>>)]) -> Res<()> {
        if changes.is_empty() {
            return Ok(());
        }
        let mut record = Map::new();
        for (name, data) in changes {
            record.insert(name.clone(), json!({"before": self.read(name)?.map(|data| base64(&data)), "after": data.as_ref().map(|data| base64(data))}));
        }
        let record = file_bytes(&Value::Object(record));
        self.write(".pcdd/pending.json", Some(&record))?;
        // A crash leaves the journal for explicit recovery, not a false success.
        for (name, data) in changes {
            self.write(name, data.as_deref())?;
        }
        self.write(".pcdd/last-update.json", Some(&record))?;
        self.write(".pcdd/pending.json", None)
    }

    /// The record of what is installed, once it is known to be complete.
    pub fn installation(&self) -> Res<Value> {
        let Some(manifest) = self.load(".pcdd/installation.json")?.filter(|manifest| is_one(manifest.get("schema"))) else {
            return conflict("Missing or unsupported installation; run init");
        };
        let version = manifest["version"].as_str().unwrap_or_default();
        let Some(skills) = skills_of(version) else {
            return conflict("Invalid managed file list");
        };
        let early = matches!(version, "0.1.0" | "0.2.0" | "0.3.0");
        let adapters = adapters_of(&manifest);
        let known = |adapter: &String| folder_of(adapter).is_some() && !(early && adapter == "antigravity");
        if adapters.is_empty() || !adapters.iter().all(known) || repeated(&adapters) {
            return conflict("Invalid adapters");
        }
        let files = manifest["files"].as_object();
        let mut expected = managed(&adapters, skills);
        if skills == SKILLS.len() && has_claude(&adapters) && files.is_some_and(|files| files.contains_key(REVIEWER)) {
            expected.insert(REVIEWER.into());
        }
        if files.is_none_or(|files| files.keys().cloned().collect::<BTreeSet<_>>() != expected) {
            return conflict("Invalid managed file list");
        }
        Ok(manifest)
    }

    /// The model of the installed reviewer, whose file is known to be intact.
    pub fn installed_model(&self, manifest: &Value) -> Res<Option<String>> {
        if manifest["files"].get(REVIEWER).is_none() {
            return Ok(None);
        }
        let text = String::from_utf8(self.read(REVIEWER)?.unwrap_or_default()).unwrap_or_default();
        Ok(text.lines().find_map(|line| line.strip_prefix("model: ")).map(str::to_owned))
    }

    pub fn verify_files(&self, manifest: &Value) -> Res<()> {
        for (name, expected) in manifest["files"].as_object().into_iter().flatten() {
            let same = match self.read(name)? {
                Some(data) => Some(file_hash(name, &data)?.as_str()) == expected.as_str(),
                None => false,
            };
            if !same {
                return conflict(format!("Managed file changed or missing: {name}"));
            }
        }
        Ok(())
    }

    pub fn install(&self, args: &Args) -> Res<Value> {
        self.pending()?;
        self.read(".pcdd/last-update.json")?; // Checks where the records go, too.
        let previous = match self.load(".pcdd/installation.json")? {
            Some(manifest) if truthy(&manifest) => Some(self.installation()?),
            _ if args.command == "update" => return conflict("Not installed; run init"),
            _ => None,
        };
        let asked = args.adapters.as_deref().filter(|adapters| !adapters.is_empty());
        let asked = asked.map(|adapters| adapters.split(',').map(str::to_owned).collect::<Vec<_>>());
        let adapters = match &previous {
            Some(manifest) => {
                self.verify_files(manifest)?;
                let adapters = adapters_of(manifest);
                if asked.is_some_and(|asked| asked != adapters) {
                    return conflict("Adapter changes require a separate installation plan");
                }
                adapters
            }
            None => {
                let adapters = asked.unwrap_or_else(|| vec!["codex".into(), "claude".into()]);
                if repeated(&adapters) || adapters.iter().any(|adapter| folder_of(adapter).is_none()) {
                    return conflict("Adapters must be a comma-separated selection of codex, claude, antigravity");
                }
                adapters
            }
        };
        let config = self.load(".pcdd/config.json")?;
        match &config {
            None if previous.is_some() => return conflict("Missing project configuration"),
            Some(config) if !is_one(config.get("schema")) || !config["gate"].is_array() || !valid_models(config) => {
                return conflict("Invalid project configuration");
            }
            _ => {}
        }
        let mut desired: Vec<(String, Vec<u8>)> = vec![(".pcdd/core.md".into(), CORE.to_vec())];
        let bridges = [("AGENTS.md", "Read \x60.pcdd/core.md\x60 for the workflow. Load only relevant skills."),
                       ("CLAUDE.md", "Read \x60AGENTS.md\x60 and \x60.pcdd/core.md\x60 before working on this project.")];
        for (name, text) in bridges {
            if name == "AGENTS.md" || has_claude(&adapters) {
                desired.push((name.into(), bridge(self.read(name)?.unwrap_or_default(), text)?));
            }
        }
        for adapter in &adapters {
            for (skill, content) in SKILLS {
                let name = skill_path(folder_of(adapter).unwrap_or_default(), skill);
                if !desired.iter().any(|(other, _)| *other == name) {
                    desired.push((name, content.to_vec()));
                }
            }
        }
        if let Some(model) = config.as_ref().and_then(reviewer_model) {
            if !has_claude(&adapters) {
                return conflict("The model of the reviewer needs the claude adapter");
            }
            desired.push((REVIEWER.into(), REVIEWER_TEXT.replace("{{model}}", model).into_bytes()));
        }
        for (name, _) in &desired {
            // A file where a folder must go would fail halfway through the writes.
            for parent in self.path(name)?.ancestors().skip(1).take_while(|parent| *parent != self.root) {
                if stat(parent, true)?.is_some_and(|found| !found.is_dir()) {
                    let parent = parent.strip_prefix(&self.root).unwrap_or(parent);
                    return conflict(format!("Unowned file already exists: {}", crate::sys::shown(parent)));
                }
            }
            let shared = name == "AGENTS.md" || name == "CLAUDE.md";
            let owned = previous.as_ref().is_some_and(|manifest| manifest["files"].get(name).is_some());
            if !shared && !owned && self.read(name)?.is_some() {
                return conflict(format!("Unowned file already exists: {name}"));
            }
        }
        if config.is_none() && self.read(".pcdd/config.json")?.is_none() {
            desired.push((".pcdd/config.json".into(), file_bytes(&json!({"schema": 1, "gate": [], "database_gate": []}))));
        }
        let mut files = Map::new();
        for (name, data) in desired.iter().filter(|(name, _)| !INTERNAL.contains(&name.as_str())) {
            files.insert(name.clone(), json!(file_hash(name, data)?));
        }
        let manifest = json!({"schema": 1, "version": VERSION, "adapters": adapters, "files": files});
        desired.push((".pcdd/installation.json".into(), file_bytes(&manifest)));
        let (mut changes, mut actions) = (Vec::new(), json!({"create": [], "update": [], "remove": [], "preserve": []}));
        // The project no longer chooses a model; the file is intact, as checked above.
        if previous.as_ref().is_some_and(|manifest| manifest["files"].get(REVIEWER).is_some())
            && !desired.iter().any(|(name, _)| name == REVIEWER) {
            actions["remove"] = json!([REVIEWER]);
            changes.push((REVIEWER.to_owned(), None));
        }
        for (name, data) in desired {
            let current = self.read(&name)?;
            let action = match &current {
                Some(current) if *current == data => "preserve",
                Some(_) => "update",
                None => "create",
            };
            actions[action].as_array_mut().expect("a list").push(json!(name));
            if action != "preserve" {
                changes.push((name, Some(data)));
            }
        }
        if !args.dry_run {
            self.transaction(&changes)?;
        }
        let names: Vec<&String> = changes.iter().map(|(name, _)| name).collect();
        Ok(json!({"version": VERSION, "dry_run": args.dry_run, "files": names, "actions": actions}))
    }

    pub fn restore(&self, recovery: bool) -> Res<Value> {
        self.read(".pcdd/last-update.json")?;
        self.read(".pcdd/pending.json")?;
        if !recovery {
            self.pending()?;
        }
        let source = if recovery { ".pcdd/pending.json" } else { ".pcdd/last-update.json" };
        let Some(Value::Object(record)) = self.load(source)?.filter(truthy) else {
            return conflict("No transaction to restore");
        };
        let everyone: Vec<String> = ADAPTERS.iter().map(|(name, _)| (*name).to_owned()).collect();
        let mut allowed = managed(&everyone, SKILLS.len());
        allowed.insert(REVIEWER.into());
        let mut changes = Vec::new();
        for (name, entry) in &record {
            if !allowed.contains(name) && !INTERNAL.contains(&name.as_str()) {
                return conflict(format!("Unsafe journal path: {name}"));
            }
            let (before, after) = (saved(entry, "before")?, saved(entry, "after")?);
            let current = self.read(name)?;
            if current != after && !(recovery && current == before) {
                return conflict(format!("Later edit prevents restore: {name}"));
            }
            changes.push((name, before));
        }
        // Recovery is repeatable after another interruption.
        if !recovery {
            self.write(".pcdd/pending.json", Some(&file_bytes(&Value::Object(record.clone()))))?;
        }
        for (name, data) in &changes {
            self.write(name, data.as_deref())?;
        }
        self.write(".pcdd/last-update.json", None)?;
        self.write(".pcdd/pending.json", None)?;
        Ok(json!({"restored": true}))
    }
}

/// The content that a transaction recorded; None when the file did not exist.
fn saved(entry: &Value, moment: &str) -> Res<Option<Vec<u8>>> {
    match entry.get(moment) {
        Some(Value::Null) => Ok(None),
        Some(Value::String(text)) => unbase64(text).map(Some),
        _ => invalid(format!("'{moment}'")),
    }
}

/// The adapters of a record; empty when any is not text.
fn adapters_of(manifest: &Value) -> Vec<String> {
    let names = manifest["adapters"].as_array().map(|names| names.iter().map(|name| name.as_str().map(str::to_owned)).collect());
    names.flatten().unwrap_or_default()
}

fn has_claude(adapters: &[String]) -> bool {
    adapters.iter().any(|adapter| adapter == "claude")
}

fn repeated(names: &[String]) -> bool {
    names.iter().collect::<BTreeSet<_>>().len() != names.len()
}

fn count(data: &[u8], wanted: &str) -> usize {
    data.windows(wanted.len()).filter(|window| *window == wanted.as_bytes()).count()
}

/// Where the block of PCDD starts and ends in a file that belongs to the project.
fn block(data: &[u8]) -> Res<(usize, usize)> {
    match (find(data, BEGIN.as_bytes()), find(data, END.as_bytes())) {
        (Some(start), Some(end)) if start <= end => Ok((start, end + END.len())),
        _ => conflict("Invalid PCDD marker order"),
    }
}

fn bridge(mut original: Vec<u8>, text: &str) -> Res<Vec<u8>> {
    let starts = count(&original, BEGIN);
    if starts != count(&original, END) || starts > 1 {
        return conflict("Invalid or duplicate PCDD markers");
    }
    let fresh = format!("{BEGIN}\n{text}\n{END}");
    if starts == 0 {
        if !original.is_empty() && !original.ends_with(b"\n") {
            original.push(b'\n');
        }
        original.extend(fresh.as_bytes());
        original.push(b'\n');
        return Ok(original);
    }
    let (start, end) = block(&original)?;
    original.splice(start..end, fresh.bytes());
    Ok(original)
}

/// Only the block counts in the files that the project shares with PCDD.
fn file_hash(name: &str, data: &[u8]) -> Res<String> {
    if name != "AGENTS.md" && name != "CLAUDE.md" {
        return Ok(digest(data));
    }
    if count(data, BEGIN) != 1 || count(data, END) != 1 {
        return Err(Fail::Conflict("Missing or duplicate PCDD bridge".into()));
    }
    let (start, end) = block(data)?;
    Ok(digest(&data[start..end]))
}
