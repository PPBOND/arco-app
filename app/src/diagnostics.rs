//! Why the app last stopped by itself.
//!
//! Three sources say so: Android's own records of ended processes, with a tombstone for native
//! crashes, the stack of an uncaught Java exception, which the activity keeps in a file, and the
//! message of a Rust panic, which [`install`] keeps in another. The settings page shows that there
//! is a report; it leaves the phone only when the user copies it, and quoted text is cut out of it.

use std::{
    fmt::Write as _,
    fs,
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};

use serde::{Deserialize, Serialize};

const PANIC: &str = "panic.txt";
const JAVA_CRASH: &str = "java-crash.txt";
const REPORT: &str = "exit-report.json";
/// Frames of the crashed thread worth reading, and the longest report to keep.
const FRAMES: usize = 32;
const LIMIT: usize = 16 * 1024;

/// The newest abnormal end and what is known about it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Report {
    /// Milliseconds since 1970.
    pub time: u64,
    pub text: String,
}

/// One of Android's records, as `ExitReport.java` writes them.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Exit {
    time: u64,
    reason: String,
    status: i64,
    description: Option<String>,
    memory_kb: u64,
    foreground: bool,
    /// Base64 of the tombstone, a protocol buffer.
    trace: Option<String>,
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |since| since.as_millis() as u64)
}

/// Keeps the message of a panic before the process ends; release builds abort on one. This takes
/// the place of Makepad's hook, which logs the message with whatever it quotes.
pub fn install(dir: &Path) {
    let file = dir.join(PANIC);
    std::panic::set_hook(Box::new(move |info| {
        let place = info
            .location()
            .map_or_else(String::new, ToString::to_string);
        let message = info
            .payload_as_str()
            .map_or_else(|| "no message".to_owned(), redact);
        let thread = std::thread::current()
            .name()
            .unwrap_or("unnamed")
            .to_owned();
        let text = format!("{message}\nat {place}\non thread {thread}\n");
        let _ = fs::write(&file, &text);
        makepad_widgets::error!("panic: {text}");
    }));
}

/// Rust quotes the string an index missed, which may be a draft: keep only its length.
fn redact(message: &str) -> String {
    let mut out = String::with_capacity(message.len());
    for (index, part) in message.split('`').enumerate() {
        if index % 2 == 0 {
            out.push_str(part);
        } else {
            let _ = write!(out, "<{} bytes>", part.len());
        }
    }
    // "it is inside '好'" names one character of it.
    match (out.find("inside '"), out.rfind("' (bytes")) {
        (Some(from), Some(to)) if from + 8 <= to => out.replace_range(from + 8..to, "…"),
        _ => {}
    }
    out
}

/// The report kept so far. Its time also marks which of Android's records are old.
pub fn load(dir: &Path) -> Option<Report> {
    serde_json::from_slice(&fs::read(dir.join(REPORT)).ok()?).ok()
}

/// Turns what the last process left behind into a new report, if it ended abnormally. `app` names
/// the build and the phone; `exits` are Android's records after `last`, and `java_dir` is where
/// the activity keeps its file.
pub fn collect(dir: &Path, java_dir: &Path, app: &str, exits: &str) -> Option<Report> {
    let exits: Vec<Exit> = serde_json::from_str(exits).unwrap_or_default();
    let panic = take(&dir.join(PANIC));
    let java = take(&java_dir.join(JAVA_CRASH));
    if exits.is_empty() && panic.is_none() && java.is_none() {
        return None;
    }
    let mut text = format!("{app}\n");
    if let Some(panic) = panic {
        let _ = write!(text, "\nRust panic: {panic}");
    }
    if let Some(java) = java {
        let _ = write!(text, "\n{java}");
    }
    for exit in &exits {
        let _ = write!(text, "\n{}\n", describe(exit));
    }
    truncate(&mut text, LIMIT);
    let report = Report {
        time: exits.first().map_or_else(now_ms, |exit| exit.time),
        text,
    };
    if let Ok(json) = serde_json::to_vec(&report) {
        let _ = fs::write(dir.join(REPORT), json);
    }
    Some(report)
}

fn take(file: &PathBuf) -> Option<String> {
    let text = fs::read(file).ok()?;
    let _ = fs::remove_file(file);
    Some(String::from_utf8_lossy(&text).into_owned())
}

fn truncate(text: &mut String, limit: usize) {
    if text.len() > limit {
        text.truncate(text.floor_char_boundary(limit));
        text.push('…');
    }
}

fn describe(exit: &Exit) -> String {
    let mut out = format!(
        "{} status={} memory={} MB {}",
        exit.reason,
        exit.status,
        exit.memory_kb / 1024,
        if exit.foreground {
            "foreground"
        } else {
            "background"
        },
    );
    if let Some(description) = exit.description.as_deref().filter(|text| !text.is_empty()) {
        let _ = write!(out, "\n{description}");
    }
    let tombstone = exit
        .trace
        .as_deref()
        .and_then(arco_mobile_core::media::decode)
        .and_then(|bytes| tombstone(&bytes));
    if let Some(tombstone) = tombstone {
        let _ = write!(out, "\n{tombstone}");
    }
    out
}

// --- tombstones --------------------------------------------------------------------------------
//
// system/core/debuggerd/proto/tombstone.proto, only the fields a crash is found with.

/// The fields of one protocol buffer message; `None` for bytes that are not one.
fn fields(mut bytes: &[u8]) -> Option<Vec<(u64, Field<'_>)>> {
    let mut out = Vec::new();
    while !bytes.is_empty() {
        let key = varint(&mut bytes)?;
        let field = match key & 7 {
            0 => Field::Number(varint(&mut bytes)?),
            1 => {
                let (value, rest) = bytes.split_first_chunk::<8>()?;
                bytes = rest;
                Field::Number(u64::from_le_bytes(*value))
            }
            2 => {
                let length = usize::try_from(varint(&mut bytes)?).ok()?;
                let (value, rest) = bytes.split_at_checked(length)?;
                bytes = rest;
                Field::Bytes(value)
            }
            5 => {
                let (value, rest) = bytes.split_first_chunk::<4>()?;
                bytes = rest;
                Field::Number(u64::from(u32::from_le_bytes(*value)))
            }
            _ => return None,
        };
        out.push((key >> 3, field));
    }
    Some(out)
}

#[derive(Clone, Copy)]
enum Field<'a> {
    Number(u64),
    Bytes(&'a [u8]),
}

fn varint(bytes: &mut &[u8]) -> Option<u64> {
    let mut value = 0;
    for shift in (0..64).step_by(7) {
        let (&byte, rest) = bytes.split_first()?;
        *bytes = rest;
        value |= u64::from(byte & 0x7F) << shift;
        if byte & 0x80 == 0 {
            return Some(value);
        }
    }
    None
}

fn number(fields: &[(u64, Field)], id: u64) -> u64 {
    fields
        .iter()
        .find_map(|(field, value)| match value {
            Field::Number(number) if *field == id => Some(*number),
            _ => None,
        })
        .unwrap_or(0)
}

fn bytes<'a>(fields: &[(u64, Field<'a>)], id: u64) -> impl Iterator<Item = &'a [u8]> {
    fields.iter().filter_map(move |(field, value)| match value {
        Field::Bytes(bytes) if *field == id => Some(*bytes),
        _ => None,
    })
}

fn string(fields: &[(u64, Field)], id: u64) -> String {
    bytes(fields, id).next().map_or_else(String::new, |text| {
        String::from_utf8_lossy(text).into_owned()
    })
}

/// The signal, the reason and the crashed thread's stack.
fn tombstone(bytes_in: &[u8]) -> Option<String> {
    let all = fields(bytes_in)?;
    let crashed = number(&all, 6);
    let mut out = String::new();
    if let Some(signal) = bytes(&all, 10).next().and_then(fields) {
        let _ = write!(out, "{} {}", string(&signal, 2), string(&signal, 4));
        if number(&signal, 8) != 0 {
            let _ = write!(out, " at {:#x}", number(&signal, 9));
        }
        out.push('\n');
    }
    let abort = string(&all, 14);
    if !abort.is_empty() {
        let _ = writeln!(out, "abort: {}", redact(&abort));
    }
    for cause in bytes(&all, 15).filter_map(fields) {
        let _ = writeln!(out, "cause: {}", string(&cause, 1));
    }
    let threads = bytes(&all, 16)
        .filter_map(fields)
        .find(|entry| number(entry, 1) == crashed)
        .and_then(|entry| bytes(&entry, 2).next().and_then(fields));
    if let Some(thread) = threads {
        let _ = writeln!(out, "thread {}", string(&thread, 2));
        for (index, frame) in bytes(&thread, 4)
            .filter_map(fields)
            .take(FRAMES)
            .enumerate()
        {
            let file = string(&frame, 6);
            let _ = write!(
                out,
                "#{index:02} {:x} {}",
                number(&frame, 1),
                file.rsplit('/').next().unwrap_or_default(),
            );
            let (function, build) = (string(&frame, 4), string(&frame, 8));
            if !function.is_empty() {
                let _ = write!(out, " {function}+{}", number(&frame, 5));
            }
            if !build.is_empty() {
                let _ = write!(out, " ({build})");
            }
            out.push('\n');
        }
    }
    (!out.is_empty()).then_some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn message(parts: &[(u64, Part)]) -> Vec<u8> {
        let mut out = Vec::new();
        let varint = |out: &mut Vec<u8>, mut value: u64| {
            while value > 0x7F {
                out.push(value as u8 | 0x80);
                value >>= 7;
            }
            out.push(value as u8);
        };
        for (id, part) in parts {
            match part {
                Part::Number(value) => {
                    varint(&mut out, id << 3);
                    varint(&mut out, *value);
                }
                Part::Bytes(bytes) => {
                    varint(&mut out, id << 3 | 2);
                    varint(&mut out, bytes.len() as u64);
                    out.extend_from_slice(bytes);
                }
            }
        }
        out
    }

    enum Part {
        Number(u64),
        Bytes(Vec<u8>),
    }

    fn text(value: &str) -> Part {
        Part::Bytes(value.as_bytes().to_vec())
    }

    fn sample() -> Vec<u8> {
        let frame = message(&[
            (1, Part::Number(0x37_1D88)),
            (4, text("render_view")),
            (5, Part::Number(24)),
            (6, text("/data/app/x/lib/arm64/libmakepad.so")),
            (8, text("abcd")),
        ]);
        let thread = |id, name| {
            message(&[
                (1, Part::Number(id)),
                (
                    2,
                    Part::Bytes(message(&[
                        (1, Part::Number(id)),
                        (2, text(name)),
                        (4, Part::Bytes(frame.clone())),
                    ])),
                ),
            ])
        };
        message(&[
            (6, Part::Number(42)),
            (
                10,
                Part::Bytes(message(&[
                    (1, Part::Number(11)),
                    (2, text("SIGSEGV")),
                    (4, text("SEGV_MAPERR")),
                    (8, Part::Number(1)),
                    (9, Part::Number(1)),
                ])),
            ),
            (
                15,
                Part::Bytes(message(&[(1, text("null pointer dereference"))])),
            ),
            (16, Part::Bytes(thread(7, "main"))),
            (16, Part::Bytes(thread(42, "makepad"))),
        ])
    }

    #[test]
    fn a_tombstone_names_the_signal_and_the_crashed_thread() {
        assert_eq!(
            tombstone(&sample()).unwrap(),
            "SIGSEGV SEGV_MAPERR at 0x1\ncause: null pointer dereference\nthread makepad\n\
             #00 371d88 libmakepad.so render_view+24 (abcd)\n"
        );
        // Cut short or not a tombstone at all: no report rather than a panic of its own.
        assert!(tombstone(&sample()[..40]).is_none());
        assert!(tombstone(&[]).is_none());
        assert!(tombstone(b"\xFF\xFF\xFF\xFF").is_none());
    }

    #[test]
    fn a_panic_message_loses_the_draft_it_quotes() {
        assert_eq!(
            redact(
                "byte index 5 is not a char boundary; it is inside '好' (bytes 3..6) of `你好吗`"
            ),
            "byte index 5 is not a char boundary; it is inside '…' (bytes 3..6) of <9 bytes>"
        );
        assert_eq!(
            redact("index out of bounds: the len is 3"),
            "index out of bounds: the len is 3"
        );
        assert!(!redact("called `Option::unwrap()` on a `None` value").contains("unwrap"));
    }

    #[test]
    fn a_report_is_made_once_and_kept() {
        let dir = std::env::temp_dir().join(format!("arco-diagnostics-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        assert_eq!(collect(&dir, &dir, "app", "[]"), None);
        assert_eq!(collect(&dir, &dir, "app", "not json"), None);

        fs::write(dir.join(PANIC), "boom\nat x.rs:1:2\n").unwrap();
        let exits = r#"[{"time":1700,"reason":"native-crash","status":11,"description":"crash",
            "memoryKb":204800,"foreground":true}]"#;
        let report = collect(&dir, &dir, "Arco Mobile 0.1.1", exits).unwrap();
        assert_eq!(report.time, 1700);
        for part in [
            "Arco Mobile 0.1.1",
            "boom",
            "native-crash status=11 memory=200 MB foreground",
            "crash",
        ] {
            assert!(report.text.contains(part), "{part}: {}", report.text);
        }
        assert_eq!(load(&dir), Some(report));
        // The files are used up and Android is asked only for newer records.
        assert_eq!(collect(&dir, &dir, "app", "[]"), None);
        fs::remove_dir_all(&dir).unwrap();
    }
}
