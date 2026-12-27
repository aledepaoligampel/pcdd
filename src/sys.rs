//! What the operating system gives: errors, names, paths, temporary files, and time.
use std::ffi::{OsStr, OsString};
use std::fs::{self, File, OpenOptions};
use std::hash::{BuildHasher, Hasher};
use std::io::{self, ErrorKind};
#[cfg(unix)]
use std::path::Component;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone)]
pub enum Fail {
    /// A state that the user has to solve; reported with the code "conflict".
    Conflict(String),
    /// Data that cannot be understood; reported with the code "invalid_state".
    Invalid(String),
    Os { message: String, path: Option<String> },
    /// The result was already printed.
    Exit(i32),
}

pub type Res<T> = Result<T, Fail>;

pub fn conflict<T>(message: impl Into<String>) -> Res<T> {
    Err(Fail::Conflict(message.into()))
}

pub fn invalid<T>(message: impl Into<String>) -> Res<T> {
    Err(Fail::Invalid(message.into()))
}

impl Fail {
    pub fn message(&self) -> String {
        match self {
            Fail::Conflict(message) | Fail::Invalid(message) | Fail::Os { message, .. } => message.clone(),
            Fail::Exit(code) => format!("exit {code}"),
        }
    }
}

pub fn os_error(error: &io::Error, path: Option<&Path>) -> Fail {
    let text = error.to_string();
    let text = text.split(" (os error").next().unwrap_or_default();
    let path = path.map(|path| fsdecode(path.as_os_str()));
    let mut message = match error.raw_os_error() {
        Some(number) => format!("[Errno {number}] {text}"),
        None => text.to_owned(),
    };
    if let Some(path) = &path {
        message += &format!(": '{path}'");
    }
    Fail::Os { message, path }
}

/// Adds to an error the path it is about.
pub fn at<T>(result: io::Result<T>, path: &Path) -> Res<T> {
    result.map_err(|error| os_error(&error, Some(path)))
}

/// Git and the system give names as bytes. Those that are not UTF-8 are kept as private characters,
/// one per byte, so that a name goes through text and JSON and comes back as the same bytes.
const RAW: u32 = 0x10_FF00;

pub fn raw_byte(byte: u8) -> char {
    char::from_u32(RAW + u32::from(byte)).expect("a valid private character")
}

pub fn as_raw_byte(character: char) -> Option<u8> {
    let code = u32::from(character);
    (RAW + 0x80..=RAW + 0xFF).contains(&code).then(|| (code - RAW) as u8)
}

pub fn decode_name(bytes: &[u8]) -> String {
    let mut text = String::new();
    for chunk in bytes.utf8_chunks() {
        text.push_str(chunk.valid());
        text.extend(chunk.invalid().iter().map(|byte| raw_byte(*byte)));
    }
    text
}

pub fn encode_name(name: &str) -> Vec<u8> {
    let mut bytes = Vec::with_capacity(name.len());
    for character in name.chars() {
        match as_raw_byte(character) {
            Some(byte) => bytes.push(byte),
            None => bytes.extend(character.encode_utf8(&mut [0; 4]).as_bytes()),
        }
    }
    bytes
}

#[cfg(unix)]
pub fn fsdecode(name: &OsStr) -> String {
    use std::os::unix::ffi::OsStrExt;
    decode_name(name.as_bytes())
}

#[cfg(not(unix))]
pub fn fsdecode(name: &OsStr) -> String {
    name.to_string_lossy().into_owned()
}

#[cfg(unix)]
pub fn native(name: &str) -> OsString {
    use std::os::unix::ffi::OsStringExt;
    OsString::from_vec(encode_name(name))
}

#[cfg(not(unix))]
pub fn native(name: &str) -> OsString {
    name.into()
}

pub fn shown(path: &Path) -> String {
    fsdecode(path.as_os_str())
}

/// Metadata, or None when there is nothing at that path.
pub fn stat(path: &Path, follow: bool) -> Res<Option<fs::Metadata>> {
    let found = if follow { fs::metadata(path) } else { fs::symlink_metadata(path) };
    match found {
        Ok(found) => Ok(Some(found)),
        Err(error) if missing(&error) => Ok(None),
        Err(error) => Err(os_error(&error, Some(path))),
    }
}

fn missing(error: &io::Error) -> bool {
    #[cfg(unix)]
    if error.raw_os_error() == Some(libc::ELOOP) {
        return true;
    }
    matches!(error.kind(), ErrorKind::NotFound | ErrorKind::NotADirectory)
}

pub fn is_link(path: &Path) -> Res<bool> {
    Ok(stat(path, false)?.is_some_and(|found| found.file_type().is_symlink()))
}

/// Absolute path without links; what does not exist is kept as written. A link that points to itself
/// stays unresolved, so it can be told apart from a missing file.
#[cfg(not(windows))]
pub fn realpath(path: &Path) -> PathBuf {
    fn push(pending: &mut Vec<OsString>, path: &Path) {
        pending.extend(path.components().rev().map(|part| part.as_os_str().to_owned()));
    }
    let mut pending = Vec::new();
    push(&mut pending, path);
    if !path.is_absolute() {
        push(&mut pending, &std::env::current_dir().unwrap_or_default());
    }
    let (mut done, mut followed) = (PathBuf::new(), 0);
    while let Some(part) = pending.pop() {
        match Path::new(&part).components().next() {
            Some(Component::RootDir) => done = PathBuf::from("/"),
            Some(Component::ParentDir) => {
                done.pop();
            }
            Some(Component::CurDir) | None => {}
            _ => {
                let next = done.join(&part);
                match fs::read_link(&next) {
                    Ok(target) if followed < 40 => {
                        followed += 1;
                        push(&mut pending, &target);
                    }
                    _ => done = next,
                }
            }
        }
    }
    done
}

#[cfg(windows)]
pub fn realpath(path: &Path) -> PathBuf {
    let absolute = std::path::absolute(path).unwrap_or_else(|_| path.to_owned());
    let mut rest = Vec::new();
    let mut base = absolute.as_path();
    loop {
        if let Ok(found) = fs::canonicalize(base) {
            let text = found.to_string_lossy().into_owned();
            let mut full = PathBuf::from(match text.strip_prefix(r"\\?\UNC\") {
                Some(share) => format!(r"\\{share}"),
                None => text.strip_prefix(r"\\?\").unwrap_or(&text).to_owned(),
            });
            full.extend(rest.iter().rev());
            return full;
        }
        match (base.parent(), base.file_name()) {
            (Some(parent), Some(name)) => {
                rest.push(name.to_owned());
                base = parent;
            }
            _ => return absolute,
        }
    }
}

pub fn random_hex() -> String {
    let mut hasher = std::collections::hash_map::RandomState::new().build_hasher();
    hasher.write_u32(std::process::id());
    format!("{:016x}", hasher.finish())
}

/// A new file that only its owner can read, with a name that nothing else uses.
pub fn temporary(folder: &Path, prefix: &str, suffix: &str) -> io::Result<(File, PathBuf)> {
    loop {
        let path = folder.join(format!("{prefix}{}{suffix}", &random_hex()[..8]));
        let mut options = OpenOptions::new();
        options.read(true).write(true).create_new(true);
        #[cfg(unix)]
        std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
        // Others may read and write it, but not take its place while it is open.
        #[cfg(windows)]
        std::os::windows::fs::OpenOptionsExt::share_mode(&mut options, 3);
        match options.open(&path) {
            Err(error) if error.kind() == ErrorKind::AlreadyExists => continue,
            result => return result.map(|file| (file, path)),
        }
    }
}

/// Replaces a file in one step, so a reader sees the previous content or the new one, never a part.
pub fn replace(path: &Path, prefix: &str, data: &[u8], durable: bool) -> Res<()> {
    let folder = path.parent().unwrap_or(Path::new("."));
    let (mut file, name) = at(temporary(folder, prefix, ""), folder)?;
    let written = io::Write::write_all(&mut file, data).and_then(|()| if durable { sync(&file) } else { Ok(()) });
    drop(file);
    let result = written.and_then(|()| fs::rename(&name, path));
    if result.is_err() {
        let _ = fs::remove_file(&name);
    }
    at(result, path)
}

#[cfg(unix)]
fn sync(file: &File) -> io::Result<()> {
    use std::os::fd::AsRawFd;
    // Not sync_all: on macOS it also waits for the disk's own cache, which costs far more.
    if unsafe { libc::fsync(file.as_raw_fd()) } == 0 { Ok(()) } else { Err(io::Error::last_os_error()) }
}

#[cfg(not(unix))]
fn sync(file: &File) -> io::Result<()> {
    file.sync_all()
}

/// Entries of a folder, in order; none when it is not a folder.
pub fn listing(folder: &Path) -> Res<Vec<PathBuf>> {
    if !folder.is_dir() {
        return Ok(Vec::new());
    }
    let mut found = Vec::new();
    for entry in at(fs::read_dir(folder), folder)? {
        found.push(at(entry, folder)?.path());
    }
    found.sort();
    Ok(found)
}

/// Names of the Markdown files of a folder, without the extension.
pub fn documents(folder: &Path) -> Res<Vec<String>> {
    let mut names: Vec<String> = listing(folder)?.iter().map(|path| fsdecode(path.file_name().unwrap_or_default()))
        .filter(|name| name.ends_with(".md"))
        .map(|name| if name == ".md" { name } else { name[..name.len() - 3].to_owned() })
        .collect();
    names.sort();
    Ok(names)
}

pub fn now() -> f64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0.0, |time| time.as_secs_f64())
}

pub fn stamp(seconds: f64) -> String {
    use chrono::TimeZone;
    chrono::Local.timestamp_opt(seconds.floor() as i64, 0).earliest()
        .map_or_else(String::new, |time| time.format("%Y-%m-%dT%H:%M:%S%z").to_string())
}

pub fn env(name: &str) -> Option<String> {
    std::env::var_os(name).map(|value| fsdecode(&value))
}

/// Lines as a person counts them, whatever the line ending.
pub fn split_lines(text: &str) -> Vec<&str> {
    let mut lines = Vec::new();
    let mut start = 0;
    let mut characters = text.char_indices().peekable();
    while let Some((index, character)) = characters.next() {
        if !matches!(character, '\n' | '\r' | '\x0b' | '\x0c' | '\x1c'..='\x1e' | '\u{85}' | '\u{2028}' | '\u{2029}') {
            continue;
        }
        lines.push(&text[start..index]);
        start = index + character.len_utf8();
        if character == '\r' && characters.peek().is_some_and(|(_, next)| *next == '\n') {
            characters.next();
            start += 1;
        }
    }
    if start < text.len() {
        lines.push(&text[start..]);
    }
    lines
}

pub fn digest(data: &[u8]) -> String {
    use sha2::{Digest, Sha256};
    hex(&Sha256::digest(data))
}

pub fn hex(data: &[u8]) -> String {
    data.iter().map(|byte| format!("{byte:02x}")).collect()
}

pub fn find(data: &[u8], wanted: &[u8]) -> Option<usize> {
    data.windows(wanted.len()).position(|window| window == wanted)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_that_are_not_text_come_back_as_the_same_bytes() {
        let name = b"a\xff\xc3\xb1\x80.txt";
        assert_eq!(encode_name(&decode_name(name)), name);
        assert_eq!(split_lines("a\r\nb\rc\n\nd"), ["a", "b", "c", "", "d"]);
    }
}
