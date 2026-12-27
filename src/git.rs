//! What Git says about the project. Starting it is most of what a command costs.
use crate::sys::{decode_name, native, realpath, Res};
use std::collections::{BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Mutex;

/// Git exports these to hooks; with them, the folder passed to git -C is misread.
const HOOK_VARIABLES: [&str; 5] = ["GIT_DIR", "GIT_WORK_TREE", "GIT_INDEX_FILE", "GIT_PREFIX", "GIT_COMMON_DIR"];

pub struct Layout {
    pub git_dir: PathBuf,
    pub common_dir: PathBuf,
    pub top: PathBuf,
}

/// What each question answered; None when Git failed.
type Memory = HashMap<Vec<String>, Option<Vec<u8>>>;

pub struct Git {
    pub root: PathBuf,
    /// None outside a work tree.
    pub layout: Option<Layout>,
    /// A command that writes nothing asks each thing once; one that runs the gate asks again, because
    /// the files can change while it runs.
    memory: Option<Mutex<Memory>>,
}

pub fn command(folder: &Path, args: &[&str]) -> Command {
    let mut command = Command::new("git");
    command.arg("-C").arg(folder).args(args.iter().map(|arg| native(arg)));
    for name in HOOK_VARIABLES {
        command.env_remove(name);
    }
    command.stdin(Stdio::inherit());
    command
}

/// Output, or None when Git is missing or the command fails.
pub fn ask(folder: &Path, args: &[&str]) -> Option<Vec<u8>> {
    let output = command(folder, args).output().ok()?;
    crate::project::interrupts::notice(output.status);
    output.status.success().then_some(output.stdout)
}

pub fn names(output: &[u8]) -> BTreeSet<String> {
    output.split(|byte| *byte == 0).filter(|name| !name.is_empty()).map(decode_name).collect()
}

impl Git {
    pub fn new(root: &Path, remember: bool) -> Git {
        let output = ask(root, &["rev-parse", "--git-dir", "--git-common-dir", "--show-toplevel"]).unwrap_or_default();
        let text = decode_name(&output);
        let lines: Vec<&str> = text.split('\n').collect();
        let folder = |line: &str| realpath(&root.join(native(line)));
        let layout = (lines.len() >= 3).then(|| Layout { git_dir: folder(lines[0]), common_dir: folder(lines[1]), top: folder(lines[2]) });
        Git { root: root.to_owned(), layout, memory: remember.then(Mutex::default) }
    }

    pub fn run(&self, args: &[&str]) -> Option<Vec<u8>> {
        let Some(memory) = &self.memory else {
            return ask(&self.root, args);
        };
        let key: Vec<String> = args.iter().map(|arg| (*arg).to_owned()).collect();
        let mut memory = memory.lock().expect("no other thread fails");
        memory.entry(key).or_insert_with(|| ask(&self.root, args)).clone()
    }

    pub fn head(&self) -> Option<String> {
        self.run(&["rev-parse", "--verify", "-q", "HEAD^{commit}"]).map(|output| decode_name(&output).trim().to_owned())
    }

    /// Whether HEAD is that commit or comes after it.
    pub fn descends(&self, commit: &str) -> bool {
        self.run(&["merge-base", "--is-ancestor", commit, "HEAD"]).is_some()
    }

    /// Files that Git lists with these arguments, or an error that says so.
    pub fn list(&self, args: &[&str]) -> Res<BTreeSet<String>> {
        match self.run(args) {
            Some(output) => Ok(names(&output)),
            None => crate::sys::conflict("Git could not list the changed files"),
        }
    }
}
