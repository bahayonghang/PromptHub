//! Diagnostic build only. Never record argument values, paths, SQL, or results.
use std::fs::File;
use std::io::{BufWriter, Write};
use std::path::Path;
use std::sync::Mutex;

#[link(name = "kernel32")]
extern "system" {
    fn QueryPerformanceCounter(value: *mut i64) -> i32;
    fn QueryPerformanceFrequency(value: *mut i64) -> i32;
}

fn ticks() -> i64 {
    let mut value = 0;
    // SAFETY: Windows writes one LARGE_INTEGER to this aligned i64.
    if unsafe { QueryPerformanceCounter(&mut value) } == 0 {
        return 0;
    }
    value
}

#[derive(Clone, Copy, Debug)]
pub enum Kind {
    AppStatus,
    FolderList,
    TagList,
    TypeList,
    Search,
    Counts,
    Update,
    ReadConnection,
    EnumerateTags,
    GroupTags,
    CountSql,
    PageSql,
    PresentRows,
}

const LIMIT: usize = 8192;
struct Trace {
    output: File,
    rows: Vec<(Kind, i64, i64)>,
    invalid: bool,
}
static TRACE: Mutex<Option<Trace>> = Mutex::new(None);

pub fn start(root: &Path) -> bool {
    if !root.join("fixture.json").is_file() || !root.join("data/prompthub.db").is_file() {
        return false;
    }
    let mut slot = TRACE.lock().unwrap();
    if slot.is_some() {
        return false;
    }
    let Ok(output) = File::create_new(root.join("host-timing.csv")) else {
        return false;
    };
    *slot = Some(Trace {
        output,
        rows: Vec::with_capacity(LIMIT),
        invalid: false,
    });
    true
}

pub struct Span(Kind, i64);
impl Span {
    pub fn begin(kind: Kind) -> Self {
        Self(kind, ticks())
    }
}
impl Drop for Span {
    fn drop(&mut self) {
        let end = ticks();
        let mut slot = TRACE.lock().unwrap();
        if let Some(trace) = slot.as_mut() {
            if trace.rows.len() == LIMIT || self.1 <= 0 || end < self.1 {
                trace.invalid = true;
            } else {
                trace.rows.push((self.0, self.1, end));
            }
        }
    }
}

pub fn finish() -> bool {
    let Some(trace) = TRACE.lock().unwrap().take() else {
        return false;
    };
    let mut frequency = 0;
    // SAFETY: Windows writes one LARGE_INTEGER to this aligned i64.
    if trace.invalid
        || trace.rows.is_empty()
        || unsafe { QueryPerformanceFrequency(&mut frequency) } == 0
        || frequency <= 0
    {
        return false;
    }
    let mut writer = BufWriter::new(trace.output);
    if writeln!(writer, "frequency,{frequency}").is_err() {
        return false;
    }
    for (kind, start, end) in trace.rows {
        if writeln!(writer, "{kind:?},{start},{end}").is_err() {
            return false;
        }
    }
    writeln!(writer, "complete").is_ok() && writer.flush().is_ok()
}
