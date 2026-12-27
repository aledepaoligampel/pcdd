//! JSON as the previous versions wrote it: the files and the reports are read by other programs.
use crate::sys::{as_raw_byte, invalid, raw_byte, Res};
use serde_json::Value;

/// How the text looks: compact for a report, spaced for a receipt, indented for a project file.
#[derive(Clone, Copy, PartialEq)]
pub enum Style {
    Compact,
    Spaced,
    Indented,
}

pub fn dumps(value: &Value, style: Style, ascii: bool) -> String {
    let mut out = String::new();
    write(value, style, ascii, 0, &mut out);
    out
}

/// A file of the project: indented, readable accents, final newline.
pub fn file_bytes(value: &Value) -> Vec<u8> {
    let mut text = dumps(value, Style::Indented, false).into_bytes();
    text.push(b'\n');
    text
}

fn write(value: &Value, style: Style, ascii: bool, depth: usize, out: &mut String) {
    match value {
        Value::String(text) => write_text(text, ascii, out),
        Value::Array(items) => {
            out.push('[');
            for (index, item) in items.iter().enumerate() {
                separate(index, style, depth + 1, out);
                write(item, style, ascii, depth + 1, out);
            }
            close(items.is_empty(), style, depth, out);
            out.push(']');
        }
        Value::Object(items) => {
            out.push('{');
            for (index, (name, item)) in items.iter().enumerate() {
                separate(index, style, depth + 1, out);
                write_text(name, ascii, out);
                out.push_str(if style == Style::Compact { ":" } else { ": " });
                write(item, style, ascii, depth + 1, out);
            }
            close(items.is_empty(), style, depth, out);
            out.push('}');
        }
        other => out.push_str(&other.to_string()),
    }
}

fn separate(index: usize, style: Style, depth: usize, out: &mut String) {
    if index > 0 {
        out.push_str(if style == Style::Spaced { ", " } else { "," });
    }
    if style == Style::Indented {
        out.push('\n');
        out.push_str(&"  ".repeat(depth));
    }
}

fn close(empty: bool, style: Style, depth: usize, out: &mut String) {
    if style == Style::Indented && !empty {
        out.push('\n');
        out.push_str(&"  ".repeat(depth));
    }
}

fn write_text(text: &str, ascii: bool, out: &mut String) {
    out.push('"');
    for character in text.chars() {
        match character {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            '\x08' => out.push_str("\\b"),
            '\x0c' => out.push_str("\\f"),
            character if character < ' ' || (ascii && character == '\x7f') => escape(u32::from(character), out),
            character if ascii && !character.is_ascii() => match as_raw_byte(character) {
                Some(byte) => escape(0xDC00 + u32::from(byte), out),
                None => character.encode_utf16(&mut [0; 2]).iter().for_each(|unit| escape(u32::from(*unit), out)),
            },
            character => out.push(character),
        }
    }
    out.push('"');
}

fn escape(unit: u32, out: &mut String) {
    out.push_str(&format!("\\u{unit:04x}"));
}

/// More levels than any real document has, and few enough for the stack.
const DEEPEST: usize = 500;

/// The text of a file that Windows tools saved as UTF-16, or None when it is not one.
fn from_utf16(data: &[u8]) -> Option<String> {
    let (big, start) = match data {
        [0xFE, 0xFF, ..] => (true, 2),
        [0xFF, 0xFE, ..] => (false, 2),
        [0, other, ..] if *other != 0 => (true, 0),
        [other, 0, ..] if *other != 0 => (false, 0),
        _ => return None,
    };
    let units = data[start..].chunks(2).map(|pair| {
        let pair = [pair[0], *pair.get(1)?];
        Some(if big { u16::from_be_bytes(pair) } else { u16::from_le_bytes(pair) })
    });
    String::from_utf16(&units.collect::<Option<Vec<u16>>>()?).ok()
}

/// How many levels a document has inside each other.
fn depth(data: &[u8]) -> usize {
    let (mut level, mut most, mut quoted, mut escaped) = (0usize, 0, false, false);
    for byte in data {
        match byte {
            _ if escaped => escaped = false,
            b'\\' if quoted => escaped = true,
            b'"' => quoted = !quoted,
            b'[' | b'{' if !quoted => {
                level += 1;
                most = most.max(level);
            }
            b']' | b'}' if !quoted => level = level.saturating_sub(1),
            _ => {}
        }
    }
    most
}

fn parse(data: &[u8]) -> serde_json::Result<Value> {
    serde_json::from_slice(data).or_else(|error| {
        if !(128..=DEEPEST).contains(&depth(data)) {
            return Err(error);
        }
        let mut reader = serde_json::Deserializer::from_slice(data);
        reader.disable_recursion_limit();
        let mut values = reader.into_iter::<Value>();
        match (values.next(), values.next()) {
            (Some(Ok(value)), None) => Ok(value),
            _ => Err(error),
        }
    })
}

pub fn loads(data: &[u8]) -> Res<Value> {
    let decoded = from_utf16(data);
    let data = decoded.as_ref().map_or(data, |text| text.as_bytes());
    let data = data.strip_prefix(b"\xef\xbb\xbf").unwrap_or(data);
    parse(data).or_else(|error| {
        // Half of a character pair is valid for other writers: a cut text, or a name that is not UTF-8.
        let repaired = std::str::from_utf8(data).ok().and_then(repair);
        match repaired.map(|text| parse(text.as_bytes())) {
            Some(Ok(value)) => Ok(value),
            _ => invalid(error.to_string()),
        }
    })
}

/// The text with every lone surrogate escape replaced, or None when it has none.
fn repair(text: &str) -> Option<String> {
    let unit = |at: usize| {
        text.get(at..at + 6).and_then(|part| part.strip_prefix("\\u")).and_then(|part| u32::from_str_radix(part, 16).ok())
    };
    let (mut out, mut kept, mut at, mut found) = (String::new(), 0, 0, false);
    let bytes = text.as_bytes();
    while at < bytes.len() {
        if bytes[at] != b'\\' {
            at += 1;
            continue;
        }
        match unit(at) {
            Some(0xD800..=0xDBFF) if matches!(unit(at + 6), Some(0xDC00..=0xDFFF)) => at += 12,
            Some(code @ 0xD800..=0xDFFF) => {
                out.push_str(&text[kept..at]);
                out.push(if (0xDC80..=0xDCFF).contains(&code) { raw_byte((code - 0xDC00) as u8) } else { '\u{fffd}' });
                at += 6;
                kept = at;
                found = true;
            }
            _ => at += 2,
        }
    }
    found.then(|| out + &text[kept..])
}

/// Whether a value counts as present: not null, false, zero, or empty.
pub fn truthy(value: &Value) -> bool {
    match value {
        Value::Null => false,
        Value::Bool(value) => *value,
        Value::Number(value) => value.as_f64() != Some(0.0),
        Value::String(value) => !value.is_empty(),
        Value::Array(value) => !value.is_empty(),
        Value::Object(value) => !value.is_empty(),
    }
}

pub fn is_one(value: Option<&Value>) -> bool {
    value.and_then(Value::as_f64) == Some(1.0)
}

const DIGITS: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

pub fn base64(data: &[u8]) -> String {
    let mut out = String::with_capacity(data.len().div_ceil(3) * 4);
    for part in data.chunks(3) {
        let bits = part.iter().fold(0u32, |bits, byte| bits << 8 | u32::from(*byte)) << (8 * (3 - part.len()));
        for index in 0..4 {
            out.push(if index <= part.len() { DIGITS[(bits >> (18 - 6 * index)) as usize & 63] as char } else { '=' });
        }
    }
    out
}

pub fn unbase64(text: &str) -> Res<Vec<u8>> {
    let body = text.trim_end_matches('=');
    if !text.len().is_multiple_of(4) || text.len() - body.len() > 2 {
        return invalid("Incorrect padding");
    }
    let (mut out, mut bits, mut count) = (Vec::with_capacity(body.len() * 3 / 4), 0u32, 0);
    for byte in body.bytes() {
        let Some(digit) = DIGITS.iter().position(|digit| *digit == byte) else {
            return invalid("Non-base64 digit found");
        };
        bits = bits << 6 | digit as u32;
        count += 6;
        if count >= 8 {
            count -= 8;
            out.push((bits >> count) as u8);
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// JSON escapes, written with ~ in place of the backslash.
    fn escaped(text: &str) -> String {
        text.replace('~', "\\")
    }

    #[test]
    fn text_is_written_as_the_previous_versions_did() {
        let value = json!({"a": ["ñ😀\x7f\n", 1.0, null], "b": [], "c": {}});
        assert_eq!(dumps(&value, Style::Compact, true),
                   escaped(r#"{"a":["~u00f1~ud83d~ude00~u007f~n",1.0,null],"b":[],"c":{}}"#));
        assert_eq!(dumps(&json!([1, 2]), Style::Spaced, true), "[1, 2]");
        assert_eq!(dumps(&json!({"a": [1], "b": {}}), Style::Indented, false), "{\n  \"a\": [\n    1\n  ],\n  \"b\": {}\n}");
    }

    #[test]
    fn half_a_pair_does_not_make_a_document_unreadable() {
        let value = loads(escaped(r#"{"a":"~ud83d","b":"~ud83d~ude00","c":"~~ud83d","d":"~udcff"}"#).as_bytes()).unwrap();
        assert_eq!((value["a"].as_str(), value["b"].as_str()), (Some("\u{fffd}"), Some("😀")));
        assert_eq!(value["c"], json!(escaped("~ud83d")));
        assert_eq!(dumps(&value["d"], Style::Compact, true), escaped(r#""~udcff""#));
    }

    #[test]
    fn base64_goes_both_ways() {
        for data in [&b""[..], b"a", b"ab", b"abc", b"\x00\xff\x10\x80"] {
            assert_eq!(unbase64(&base64(data)).unwrap(), data);
        }
        assert_eq!(base64(b"ab"), "YWI=");
        assert!(unbase64("a").is_err() && unbase64("****").is_err());
    }
}
