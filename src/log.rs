//! Output of the gate's commands: all of it in a file, and the end of a failure for the reader.
use crate::git::Git;
use crate::sys::{find, random_hex, realpath, split_lines, temporary};
use std::fs::File;
use std::io::{self, PipeReader, PipeWriter, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, ExitStatus, Stdio};
use std::sync::mpsc::{channel, Receiver};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::time::Duration;

/// Of a failure; test tools say what failed at the end.
const SHOWN_LINES: usize = 60;
const SHOWN_SIZE: usize = 8000;
/// For what helpers of a command, such as tee, still write when it has ended.
const DRAIN: Duration = Duration::from_secs(1);

pub struct Log {
    pub path: PathBuf,
    /// Where it must end, in the place of the one of the previous run; None in the temporary folder.
    last: Option<PathBuf>,
}

impl Log {
    /// A new log in the Git folder of this work tree or, when there is none or it cannot be written, in
    /// the temporary folder of the system. Without either, None: the output is printed as it comes.
    pub fn open(git: &Git) -> Option<(File, Log)> {
        if let Some(layout) = &git.layout {
            if let Ok((file, path)) = temporary(&layout.git_dir, "pcdd-gate-", ".log") {
                let last = layout.git_dir.join("pcdd-gate.log");
                // Windows does not rename an open file: settle does it once closed.
                let path = if std::fs::rename(&path, &last).is_ok() { last.clone() } else { path };
                return Some((file, Log { path, last: Some(last) }));
            }
        }
        // There it would be one more file of the project.
        let folder = realpath(&std::env::temp_dir());
        if folder == git.root || std::env::current_dir().map_or(true, |current| realpath(&current) == folder) {
            return None;
        }
        temporary(&folder, "pcdd-gate-", ".log").ok().map(|(file, path)| (file, Log { path, last: None }))
    }

    /// Where the closed log ends up, or None when it is not kept.
    pub fn settle(self, whole: bool, failed: bool) -> Option<PathBuf> {
        if self.last.as_ref() == Some(&self.path) {
            return whole.then_some(self.path);
        }
        if let Some(last) = self.last.filter(|last| whole && std::fs::rename(&self.path, last).is_ok()) {
            return Some(last);
        }
        if whole && failed {
            return Some(self.path);
        }
        let _ = std::fs::remove_file(&self.path);
        None
    }
}

/// False when another gate that started later put its log in the place of this one.
#[cfg(unix)]
pub fn still_there(file: &File, path: &Path) -> bool {
    use std::os::unix::fs::MetadataExt;
    match (file.metadata(), std::fs::metadata(path)) {
        (Ok(ours), Ok(found)) => (ours.dev(), ours.ino()) == (found.dev(), found.ino()),
        _ => false,
    }
}

#[cfg(not(unix))]
pub fn still_there(_: &File, path: &Path) -> bool {
    path.exists() // Nobody can replace a file that is open.
}

#[derive(Default)]
struct State {
    file: Option<File>,
    broken: bool,
    recent: Vec<u8>,
    mark: Option<Vec<u8>>,
    output: Vec<u8>,
}

impl State {
    fn save(&mut self, block: &[u8]) {
        // For example, a full disk. Reading goes on, or the command would wait forever.
        if self.file.as_mut().is_some_and(|file| file.write_all(block).is_err()) {
            self.broken = true;
        }
    }
}

/// Runs commands and copies what they write to a log. They all write to one pipe that stays open
/// until the gate ends, so a server that one starts lives for the next ones. A file would not do: on
/// Linux, a script that writes to /dev/stderr by name would empty it.
pub struct Recorder {
    shared: Arc<(Mutex<State>, Condvar)>,
    target: Option<PipeWriter>,
    last: Vec<u8>,
    ended: Receiver<()>,
}

fn copy(mut source: PipeReader, shared: &(Mutex<State>, Condvar)) {
    let mut block = vec![0; 1 << 16];
    loop {
        let size = match source.read(&mut block) {
            Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
            Ok(size) if size > 0 => size,
            _ => return,
        };
        let mut state = shared.0.lock().expect("no other thread fails");
        if state.file.is_none() {
            return;
        }
        state.save(&block[..size]);
        let before = state.recent.len();
        state.recent.extend(&block[..size]);
        if let Some(mark) = state.mark.take() {
            // The mark may have started in the previous block.
            let from = before.saturating_sub(mark.len());
            match find(&state.recent[from..], &mark) {
                Some(place) => {
                    state.output = state.recent[..from + place].to_vec();
                    shared.1.notify_all();
                }
                None => state.mark = Some(mark),
            }
        }
        if state.recent.len() > 1 << 21 {
            let extra = state.recent.len() - (1 << 20);
            state.recent.drain(..extra);
        }
    }
}

impl Recorder {
    pub fn new(file: File) -> io::Result<Recorder> {
        let (source, target) = io::pipe()?;
        let shared = Arc::new((Mutex::new(State { file: Some(file), ..State::default() }), Condvar::new()));
        let (end, ended) = channel();
        std::thread::spawn({
            let shared = shared.clone();
            move || {
                copy(source, &shared);
                let _ = end.send(());
            }
        });
        Ok(Recorder { shared, target: Some(target), last: Vec::new(), ended })
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.shared.0.lock().expect("no other thread fails")
    }

    /// Exit code; the output up to the moment the command ended is kept for drain.
    pub fn run(&mut self, name: &str, mut command: Command, code: impl Fn(ExitStatus) -> i32) -> io::Result<i32> {
        {
            let mut state = self.state();
            state.save(format!("$ {name}\n").as_bytes());
            state.recent.clear();
        }
        let target = self.target.as_ref().expect("it is open until the end");
        blocking(target); // An earlier command may have changed it for all.
        // Nobody sees a question asked here, so it gets no answer instead of waiting for one.
        command.stdin(Stdio::null()).stdout(target.try_clone()?).stderr(target.try_clone()?);
        default_signals(&mut command);
        let status = command.status();
        drop(command); // It holds copies of the pipe.
        let code = code(status?);
        // What it wrote is already in the pipe, before this mark; what others write later is not its own.
        let mark = format!("\n[exit {code}, {}]\n", &random_hex()[..8]).into_bytes();
        self.last = mark.clone();
        self.state().mark = Some(mark.clone());
        let (mut target, mut rest) = (target, &mark[..]);
        while !rest.is_empty() {
            match target.write(rest) {
                Ok(size) => rest = &rest[size..],
                // A process that shares the pipe made it non-blocking, and it is full.
                Err(error) if error.kind() == io::ErrorKind::WouldBlock => std::thread::sleep(Duration::from_millis(10)),
                Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
                Err(error) => return Err(error),
            }
        }
        let state = self.shared.1.wait_while(self.state(), |state| state.mark.is_some());
        drop(state.expect("no other thread fails"));
        Ok(code)
    }

    /// Waits a moment for the helpers of the last command, and returns its output and what they wrote
    /// after it ended: nothing if something still holds the pipe, such as a server.
    pub fn drain(&mut self) -> (Vec<u8>, Vec<u8>) {
        self.target = None;
        let ended = self.ended.recv_timeout(DRAIN).is_ok();
        let mut state = self.state();
        let output = std::mem::take(&mut state.output);
        if !ended {
            return (output, Vec::new());
        }
        // Without the mark, what came later was so much that only its end is still in memory.
        let late = match find(&state.recent, &self.last) {
            Some(place) => state.recent[place + self.last.len()..].to_vec(),
            None => state.recent.clone(),
        };
        (output, late)
    }

    /// Closes the log, and says whether it holds everything.
    pub fn close(self) -> bool {
        let mut state = self.state();
        state.file = None;
        !state.broken
    }
}

#[cfg(unix)]
fn blocking(pipe: &PipeWriter) {
    use std::os::fd::AsRawFd;
    unsafe {
        let flags = libc::fcntl(pipe.as_raw_fd(), libc::F_GETFL);
        if flags >= 0 && flags & libc::O_NONBLOCK != 0 {
            libc::fcntl(pipe.as_raw_fd(), libc::F_SETFL, flags & !libc::O_NONBLOCK);
        }
    }
}

#[cfg(not(unix))]
fn blocking(_: &PipeWriter) {}

/// A limit on the size of files must not end PCDD: its log only stops growing.
#[cfg(unix)]
pub fn ignore_size_signal() {
    unsafe { libc::signal(libc::SIGXFSZ, libc::SIG_IGN) };
}

#[cfg(not(unix))]
pub fn ignore_size_signal() {}

/// The commands of the project do get that signal.
#[cfg(unix)]
fn default_signals(command: &mut Command) {
    use std::os::unix::process::CommandExt;
    unsafe {
        command.pre_exec(|| {
            libc::signal(libc::SIGXFSZ, libc::SIG_DFL);
            Ok(())
        })
    };
}

#[cfg(not(unix))]
fn default_signals(_: &mut Command) {}

/// The last lines, within a bounded size. Of a line that rewrites itself, such as a progress bar, only
/// what a terminal would end up showing.
fn tail(output: &[u8], count: usize, size: usize) -> String {
    let text = String::from_utf8_lossy(output).replace("\r\n", "\n");
    let lines: Vec<&str> = text.trim_end_matches('\n').split('\n').collect();
    let shown: Vec<&str> = lines[lines.len().saturating_sub(count)..].iter()
        .map(|line| line.trim_end_matches('\r').rsplit('\r').next().unwrap_or_default()).collect();
    let shown = shown.join("\n");
    let extra = shown.chars().count().saturating_sub(size);
    shown.chars().skip(extra).collect()
}

/// The end of a failure. The reason may be in either part, so neither pushes the other out.
pub fn ending(output: &[u8], late: &[u8]) -> String {
    let shown = tail(output, SHOWN_LINES, SHOWN_SIZE);
    if late.trim_ascii().is_empty() {
        return shown;
    }
    let (lines, size) = (split_lines(&shown).len(), shown.chars().count());
    let late = tail(late, (SHOWN_LINES / 2).max(SHOWN_LINES.saturating_sub(lines)), (SHOWN_SIZE / 2).max(SHOWN_SIZE.saturating_sub(size)));
    if shown.is_empty() {
        return late;
    }
    let (lines, size) = (split_lines(&late).len(), late.chars().count());
    format!("{}\n{late}", tail(output, SHOWN_LINES.saturating_sub(lines).max(1), SHOWN_SIZE.saturating_sub(size).max(1)))
}
