//! Running `lwasm.exe` on the editor text.
//!
//! The editor text is written to a private temporary folder as
//! [`MAIN_NAME`] and assembled there, so unsaved edits can be checked and
//! messages for the main file are easy to tell from those for INCLUDE files
//! (tagged with their own names) and macros (tagged with the macro name).
//! The source file's folder is passed with `-I` first, so INCLUDE and
//! INCLUDEBIN find the same files as when lwasm is run on the saved file.

use std::ffi::OsString;
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

use crate::listing::{self, Listing};

/// Name of the temporary copy of the editor text. `~` cannot appear in a
/// symbol or macro name, so a listing tag ending in this is the main file.
pub const MAIN_NAME: &str = "lwed~src.asm";

/// Where lwasm is usually installed on this kind of setup.
pub const DEFAULT_LWASM: &str = r"C:\Programs\lwtools\lwasm.exe";

/// lwasm is stopped after this long (runaway macro recursion).
pub const TIMEOUT: Duration = Duration::from_secs(30);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum Cpu {
    #[default]
    M6809,
    H6309,
}

impl Cpu {
    pub fn name(self) -> &'static str {
        match self {
            Cpu::M6809 => "6809",
            Cpu::H6309 => "6309",
        }
    }
    pub fn arg(self) -> &'static str {
        match self {
            Cpu::M6809 => "--6809",
            Cpu::H6309 => "--6309",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum Format {
    #[default]
    Decb,
    Raw,
    Srec,
    Ihex,
    Hex,
    Basic,
    Obj,
    Os9,
    Dragon,
    Abs,
}

impl Format {
    pub const ALL: [Format; 10] = [
        Format::Decb,
        Format::Raw,
        Format::Srec,
        Format::Ihex,
        Format::Hex,
        Format::Basic,
        Format::Obj,
        Format::Os9,
        Format::Dragon,
        Format::Abs,
    ];

    /// The `--format=` value.
    pub fn arg(self) -> &'static str {
        match self {
            Format::Decb => "decb",
            Format::Raw => "raw",
            Format::Srec => "srec",
            Format::Ihex => "ihex",
            Format::Hex => "hex",
            Format::Basic => "basic",
            Format::Obj => "obj",
            Format::Os9 => "os9",
            Format::Dragon => "dragon",
            Format::Abs => "abs",
        }
    }

    pub fn from_arg(text: &str) -> Option<Format> {
        Format::ALL.into_iter().find(|f| f.arg() == text)
    }

    pub fn extension(self) -> &'static str {
        match self {
            Format::Decb | Format::Raw | Format::Dragon => "bin",
            Format::Srec => "s19",
            Format::Ihex => "hex",
            Format::Hex => "txt",
            Format::Basic => "bas",
            Format::Obj => "o",
            Format::Os9 => "os9",
            Format::Abs => "abs",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Format::Decb => "DECB binary - CoCo LOADM (.bin)",
            Format::Raw => "Raw binary (.bin)",
            Format::Srec => "Motorola S-record (.s19)",
            Format::Ihex => "Intel HEX (.hex)",
            Format::Hex => "ASCII hex dump (.txt)",
            Format::Basic => "Color BASIC DATA loader (.bas)",
            Format::Obj => "LWLINK object file (.o)",
            Format::Os9 => "OS-9 module (.os9)",
            Format::Dragon => "Dragon DOS binary (.bin)",
            Format::Abs => "Absolute binary (.abs)",
        }
    }
}

/// Assembler settings, turned into lwasm command-line options.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Options {
    pub cpu: Cpu,
    pub format: Format,
    /// Pragmas, e.g. `6800compat`, `autobranchlength` (`--pragma=`).
    pub pragmas: Vec<String>,
    /// `SYM` or `SYM=VALUE` (`--define=`).
    pub defines: Vec<String>,
    /// Extra include folders (`--includedir=`), after the source folder.
    pub include_dirs: Vec<PathBuf>,
    /// Any other options, passed as typed (split at blanks).
    pub extra_args: Vec<String>,
}

impl Options {
    /// Options common to every run (no files).
    pub fn base_args(&self) -> Vec<String> {
        let mut args = vec![self.cpu.arg().to_owned()];
        if !self.pragmas.is_empty() {
            args.push(format!("--pragma={}", self.pragmas.join(",")));
        }
        for define in &self.defines {
            args.push(format!("--define={define}"));
        }
        for dir in &self.include_dirs {
            args.push(format!("--includedir={}", dir.display()));
        }
        args.push(format!("--format={}", self.format.arg()));
        args.extend(self.extra_args.iter().cloned());
        args
    }

    /// What to type to do the same export by hand (shown in the editor).
    pub fn command_line(
        &self,
        exe: &Path,
        source: &Path,
        output: &Path,
        listing: Option<&Path>,
    ) -> String {
        let mut parts = vec![quote(&exe.display().to_string())];
        parts.extend(self.base_args().iter().map(|a| quote(a)));
        if let Some(listing) = listing {
            parts.push(quote(&format!("--list={}", listing.display())));
            parts.push("--symbols".into());
        }
        parts.push(quote(&format!("--output={}", output.display())));
        parts.push(quote(&source.display().to_string()));
        parts.join(" ")
    }
}

fn quote(arg: &str) -> String {
    if arg.contains(' ') {
        format!("\"{arg}\"")
    } else {
        arg.to_owned()
    }
}

/// Splits a "A=1, B; C" style list (commas, semicolons or blanks).
pub fn split_list(text: &str) -> Vec<String> {
    text.split([',', ';', ' ', '\t', '\n'])
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
        .collect()
}

/// Splits a folder list (`;` or new lines; folders may contain blanks).
pub fn split_dirs(text: &str) -> Vec<PathBuf> {
    text.split([';', '\n'])
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(PathBuf::from)
        .collect()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Severity {
    Error,
    Warning,
}

/// One message from lwasm.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Diagnostic {
    pub severity: Severity,
    /// `None` for the main source; else an INCLUDE file or macro name.
    pub file: Option<String>,
    /// Line within `file` (or the main source).
    pub line: Option<usize>,
    pub message: String,
    /// Line in the editor this message belongs to (resolved for include
    /// files and macros by [`resolve_lines`]).
    pub editor_line: Option<usize>,
}

impl Diagnostic {
    pub fn is_error(&self) -> bool {
        self.severity == Severity::Error
    }
    /// "Line 8", "inc.asm line 2", "macro m1 line 1"
    pub fn place(&self) -> String {
        match (&self.file, self.line) {
            (None, Some(l)) => format!("Line {l}"),
            (Some(f), Some(l)) => format!("{f} line {l}"),
            (Some(f), None) => f.clone(),
            (None, None) => "lwasm".into(),
        }
    }
}

impl std::fmt::Display for Diagnostic {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let kind = match self.severity {
            Severity::Error => "error",
            Severity::Warning => "warning",
        };
        write!(f, "{}: {kind}: {}", self.place(), self.message)
    }
}

fn is_main_file(name: &str) -> bool {
    let name = name.trim();
    name == MAIN_NAME
        || name.ends_with(&format!("\\{MAIN_NAME}"))
        || name.ends_with(&format!("/{MAIN_NAME}"))
}

/// True for listing tags (last 17 chars of a file name) of the main file.
pub fn is_main_tag(tag: &str) -> bool {
    tag.trim().ends_with(MAIN_NAME)
}

/// Reads lwasm's messages from its standard error and output:
/// `file(12) : ERROR : text` (followed by an echo of the line) and, after a
/// successful run, `Warning (file:12): text`.
pub fn parse_messages(stderr: &str, stdout: &str) -> Vec<Diagnostic> {
    let mut out = Vec::new();
    let mut lines = stderr.lines().chain(stdout.lines()).peekable();
    while let Some(raw) = lines.next() {
        let row = raw.trim_end_matches('\r');
        if let Some(d) = parse_error_row(row) {
            // Skip the echo of the source line that follows.
            if lines
                .peek()
                .is_some_and(|next| next.contains(':') && !next.contains(" : "))
            {
                lines.next();
            }
            out.push(d);
        } else if let Some(d) = parse_warning_row(row) {
            out.push(d);
        } else if row.trim().is_empty() || row.starts_with("Warning: ") {
            continue;
        } else if !row.starts_with("include:") && !looks_like_echo(row) {
            // Fatal messages without a line (bad option, missing file).
            out.push(Diagnostic {
                severity: Severity::Error,
                file: None,
                line: None,
                message: row.trim().to_owned(),
                editor_line: None,
            });
        }
    }
    out
}

/// `t.asm:00008 \tLDW\t#1` echo lines.
fn looks_like_echo(row: &str) -> bool {
    row.find(':').is_some_and(|i| {
        let rest = &row[i + 1..];
        rest.len() >= 5 && rest[..5].bytes().all(|b| b.is_ascii_digit())
    })
}

fn named_file(name: &str) -> Option<String> {
    if is_main_file(name) {
        None
    } else {
        Some(name.trim().to_owned())
    }
}

fn parse_error_row(row: &str) -> Option<Diagnostic> {
    // file(12) : ERROR : message
    let (head, message) = row.split_once(" : ").and_then(|(head, rest)| {
        let (kind, message) = rest.split_once(" : ")?;
        Some(((head, kind), message))
    })?;
    let (file_line, kind) = head;
    let severity = match kind.trim() {
        "ERROR" => Severity::Error,
        "WARNING" => Severity::Warning,
        _ => return None,
    };
    let open = file_line.rfind('(')?;
    let line = file_line[open + 1..].strip_suffix(')')?.parse().ok()?;
    let file = &file_line[..open];
    Some(Diagnostic {
        severity,
        file: named_file(file),
        line: Some(line),
        message: message.trim().to_owned(),
        editor_line: None,
    })
}

fn parse_warning_row(row: &str) -> Option<Diagnostic> {
    // Warning (file:12): message
    let rest = row.strip_prefix("Warning (")?;
    let (place, message) = rest.split_once("): ")?;
    let colon = place.rfind(':')?;
    let line = place[colon + 1..].parse().ok()?;
    Some(Diagnostic {
        severity: Severity::Warning,
        file: named_file(&place[..colon]),
        line: Some(line),
        message: message.trim().to_owned(),
        editor_line: None,
    })
}

/// Fills `editor_line`: main-file lines as they are; INCLUDE file messages
/// on the INCLUDE line naming that file; macro messages inside the macro
/// definition (`name MACRO` line + n).
pub fn resolve_lines(diagnostics: &mut [Diagnostic], source: &str) {
    let lines: Vec<&str> = source.split('\n').collect();
    let line_count = lines.len();
    for d in diagnostics.iter_mut() {
        d.editor_line = match (&d.file, d.line) {
            (None, Some(l)) if l <= line_count => Some(l),
            (Some(file), line) => include_line(&lines, file)
                .or_else(|| macro_line(&lines, file).map(|start| start + line.unwrap_or(0)))
                .filter(|l| *l <= line_count),
            _ => None,
        };
    }
}

fn base_name(path: &str) -> String {
    let path = path.trim().trim_matches('"');
    path.rsplit(['\\', '/'])
        .next()
        .unwrap_or(path)
        .to_ascii_lowercase()
}

fn include_line(lines: &[&str], file: &str) -> Option<usize> {
    let wanted = base_name(file);
    lines
        .iter()
        .position(|text| {
            let f = crate::text::fields(text);
            let op = f.opcode(text).unwrap_or("").to_ascii_uppercase();
            matches!(op.as_str(), "INCLUDE" | "USE" | "INCLUDEBIN" | "INCL")
                && f.operand(text)
                    .is_some_and(|o| base_name(o.split(',').next().unwrap_or(o)) == wanted)
        })
        .map(|i| i + 1)
}

fn macro_line(lines: &[&str], name: &str) -> Option<usize> {
    lines
        .iter()
        .position(|text| {
            let f = crate::text::fields(text);
            f.label(text) == Some(name)
                && f.opcode(text)
                    .is_some_and(|o| o.eq_ignore_ascii_case("MACRO"))
        })
        .map(|i| i + 1)
}

/// Where to find lwasm.exe: the configured path, beside this program,
/// [`DEFAULT_LWASM`], then the PATH.
pub fn find_lwasm(configured: &str) -> Option<PathBuf> {
    let configured = configured.trim().trim_matches('"');
    if !configured.is_empty() {
        let p = PathBuf::from(configured);
        return p.is_file().then_some(p);
    }
    let beside = std::env::current_exe()
        .ok()
        .and_then(|exe| exe.parent().map(|d| d.join("lwasm.exe")));
    let path_dirs = std::env::var_os("PATH")
        .map(|p| std::env::split_paths(&p).collect::<Vec<_>>())
        .unwrap_or_default();
    beside
        .into_iter()
        .chain(std::iter::once(PathBuf::from(DEFAULT_LWASM)))
        .chain(path_dirs.into_iter().map(|d| d.join("lwasm.exe")))
        .find(|p| p.is_file())
}

fn command(exe: &Path) -> Command {
    #[allow(unused_mut)]
    let mut cmd = Command::new(exe);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    cmd
}

/// `lwasm from lwtools 4.24`, or an error text.
pub fn version(exe: &Path) -> Result<String, String> {
    let out = command(exe)
        .arg("--version")
        .output()
        .map_err(|e| format!("cannot run {}: {e}", exe.display()))?;
    let text = String::from_utf8_lossy(&out.stdout);
    Ok(text.lines().next().unwrap_or("").trim().to_owned())
}

/// What to assemble.
#[derive(Debug, Clone)]
pub struct Job {
    pub exe: PathBuf,
    pub options: Options,
    /// Editor text (LF line ends).
    pub source: String,
    /// Write the text back as Latin-1 (it was read that way).
    pub latin1: bool,
    /// The saved file, if any: its folder is searched for INCLUDE files.
    pub source_path: Option<PathBuf>,
    /// Write the output file here; `None` = a temporary file that is read
    /// back into [`Run::output`].
    pub output: Option<PathBuf>,
    /// Also copy the listing / map / symbol dump here (export).
    pub listing_copy: Option<PathBuf>,
    pub map_file: Option<PathBuf>,
    pub symbol_dump: Option<PathBuf>,
    /// Open editor tabs for files this source INCLUDEs: (path as the
    /// INCLUDE line names it, relative to the main file; text; Latin-1).
    /// They are written beside the temporary main file, which lwasm
    /// searches first, so unsaved include tabs are assembled as shown.
    pub overlays: Vec<(PathBuf, String, bool)>,
}

/// Result of one lwasm run.
#[derive(Debug, Clone, Default)]
pub struct Run {
    /// Command actually run (temporary file names included).
    pub command: String,
    pub exit_code: Option<i32>,
    pub stdout: String,
    pub stderr: String,
    pub diagnostics: Vec<Diagnostic>,
    pub listing_text: String,
    pub listing: Listing,
    /// Output file contents when the output went to a temporary file.
    pub output: Vec<u8>,
    pub elapsed: Duration,
    /// Could not run lwasm at all (missing exe, timeout, ...).
    pub failure: Option<String>,
}

impl Run {
    pub fn error_count(&self) -> usize {
        self.diagnostics.iter().filter(|d| d.is_error()).count()
            + usize::from(self.failure.is_some())
    }
    pub fn succeeded(&self) -> bool {
        self.failure.is_none() && self.exit_code == Some(0)
    }
}

static RUN_COUNTER: AtomicU64 = AtomicU64::new(0);

/// A fresh private folder for one run; removed when dropped.
struct WorkDir(PathBuf);

impl WorkDir {
    fn new() -> std::io::Result<Self> {
        let n = RUN_COUNTER.fetch_add(1, Ordering::SeqCst);
        let dir = std::env::temp_dir().join(format!("lwasm-editor-{}-{n}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir)?;
        Ok(Self(dir))
    }
}

impl Drop for WorkDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

pub fn run(job: &Job) -> Run {
    let started = Instant::now();
    let mut run = Run::default();
    let result = run_inner(job, &mut run);
    if let Err(error) = result {
        run.failure = Some(error);
    }
    run.elapsed = started.elapsed();
    run
}

fn run_inner(job: &Job, run: &mut Run) -> Result<(), String> {
    if !job.exe.is_file() {
        return Err(format!(
            "lwasm.exe not found at {} - set its location in Build > Options",
            job.exe.display()
        ));
    }
    let work = WorkDir::new().map_err(|e| format!("cannot create a temporary folder: {e}"))?;
    let src = work.0.join(MAIN_NAME);
    fs::write(&src, crate::text::encode(&job.source, job.latin1, false))
        .map_err(|e| format!("cannot write {}: {e}", src.display()))?;
    for (relative, text, latin1) in &job.overlays {
        // Only plain relative paths: never write outside the work folder.
        if relative.is_absolute()
            || relative
                .components()
                .any(|c| !matches!(c, std::path::Component::Normal(_)))
        {
            continue;
        }
        let target = work.0.join(relative);
        if let Some(dir) = target.parent() {
            let _ = fs::create_dir_all(dir);
        }
        fs::write(&target, crate::text::encode(text, *latin1, false))
            .map_err(|e| format!("cannot write {}: {e}", target.display()))?;
    }
    let list = work.0.join("listing.lst");
    let temp_out = work.0.join("output.bin");
    let output = job.output.clone().unwrap_or_else(|| temp_out.clone());

    let mut options = job.options.clone();
    // Cycle counts in the listing (help bar, gutter); listing-only.
    options.pragmas.insert(0, "c".into());
    let source_dir = job
        .source_path
        .as_deref()
        .and_then(Path::parent)
        .filter(|d| !d.as_os_str().is_empty())
        .map(Path::to_path_buf);
    if let Some(dir) = &source_dir {
        options.include_dirs.insert(0, dir.clone());
    }
    let mut args: Vec<OsString> = options
        .base_args()
        .into_iter()
        .map(OsString::from)
        .collect();
    args.push(format!("--list={}", list.display()).into());
    args.push("--symbols".into());
    args.push("--tabs=0".into());
    if let Some(map) = &job.map_file {
        args.push(format!("--map={}", map.display()).into());
    }
    if let Some(sym) = &job.symbol_dump {
        args.push(format!("--symbol-dump={}", sym.display()).into());
    }
    args.push(format!("--output={}", output.display()).into());
    // Full path with `/` separators: lwasm (Windows build) finds a file's
    // folder only by `/`. With it, INCLUDE looks beside the temporary main
    // file first (the open include tabs, `job.overlays`), then in the -I
    // folders, starting with the source folder, as the manual describes.
    // The current folder is still the source folder.
    args.push(src.to_string_lossy().replace('\\', "/").into());
    run.command = std::iter::once(job.exe.display().to_string())
        .chain(args.iter().map(|a| quote(&a.to_string_lossy())))
        .collect::<Vec<_>>()
        .join(" ");

    let mut child = command(&job.exe)
        .args(&args)
        .current_dir(
            source_dir
                .as_deref()
                .filter(|d| d.is_dir())
                .unwrap_or(&work.0),
        )
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("cannot run {}: {e}", job.exe.display()))?;
    let mut stdout = child.stdout.take().expect("piped");
    let mut stderr = child.stderr.take().expect("piped");
    let out_thread = std::thread::spawn(move || {
        let mut buf = Vec::new();
        let _ = stdout.read_to_end(&mut buf);
        buf
    });
    let err_thread = std::thread::spawn(move || {
        let mut buf = Vec::new();
        let _ = stderr.read_to_end(&mut buf);
        buf
    });
    let started = Instant::now();
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) if started.elapsed() > TIMEOUT => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(format!(
                    "lwasm did not finish within {} s and was stopped (endless macro recursion?)",
                    TIMEOUT.as_secs()
                ));
            }
            Ok(None) => std::thread::sleep(Duration::from_millis(3)),
            Err(e) => return Err(format!("lwasm failed: {e}")),
        }
    };
    run.exit_code = status.code();
    run.stdout = String::from_utf8_lossy(&out_thread.join().unwrap_or_default()).into_owned();
    run.stderr = String::from_utf8_lossy(&err_thread.join().unwrap_or_default()).into_owned();
    run.diagnostics = parse_messages(&run.stderr, &run.stdout);
    resolve_lines(&mut run.diagnostics, &job.source);
    if run.exit_code != Some(0) && !run.diagnostics.iter().any(Diagnostic::is_error) {
        run.diagnostics.push(Diagnostic {
            severity: Severity::Error,
            file: None,
            line: None,
            message: format!("lwasm stopped with exit code {:?}", run.exit_code),
            editor_line: None,
        });
    }
    if let Ok(bytes) = fs::read(&list) {
        run.listing_text = crate::text::decode(&bytes).text;
        run.listing = listing::parse(&run.listing_text);
    }
    if job.output.is_none() {
        run.output = fs::read(&temp_out).unwrap_or_default();
    }
    if let Some(copy) = &job.listing_copy
        && run.exit_code == Some(0)
    {
        fs::copy(&list, copy).map_err(|e| format!("cannot write {}: {e}", copy.display()))?;
    }
    Ok(())
}

/// Execution address from a DECB binary's postamble ($FF 00 00 hi lo).
pub fn decb_entry(bytes: &[u8]) -> Option<u16> {
    let mut at = 0;
    while at + 5 <= bytes.len() {
        match bytes[at] {
            0x00 => {
                let len = u16::from_be_bytes([bytes[at + 1], bytes[at + 2]]) as usize;
                at += 5 + len;
            }
            0xFF => return Some(u16::from_be_bytes([bytes[at + 3], bytes[at + 4]])),
            _ => return None,
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn error_rows_and_echo_lines() {
        let stderr = "lwed~src.asm(8) : ERROR : Illegal use of 6309 instruction in 6809 mode (LDW)\r\n\
lwed~src.asm:00008 \tLDW\t#1\r\n\r\n\
inc.asm(2) : ERROR : Undefined symbol nope\r\n\
include:inc.asm:00002 \tLDA\tnope\r\n\r\n\
C:\\tmp\\lwed~src.asm(11) : WARNING : Error careful\r\n\
lwed~src.asm:00011 \tWARNING\tcareful\r\n";
        let d = parse_messages(stderr, "");
        assert_eq!(d.len(), 3, "{d:#?}");
        assert_eq!(d[0].file, None);
        assert_eq!(d[0].line, Some(8));
        assert!(d[0].message.starts_with("Illegal use of 6309"));
        assert_eq!(d[1].file.as_deref(), Some("inc.asm"));
        assert_eq!(d[2].severity, Severity::Warning);
        assert_eq!(d[2].file, None);
    }

    #[test]
    fn success_warnings_and_fatal_lines() {
        let d = parse_messages("", "Warning (lwed~src.asm:10): Error careful\r\n");
        assert_eq!(d.len(), 1);
        assert_eq!((d[0].line, d[0].severity), (Some(10), Severity::Warning));
        let d = parse_messages("Invalid output format: bogus\r\n", "");
        assert_eq!(d[0].message, "Invalid output format: bogus");
        assert_eq!(d[0].line, None);
    }

    #[test]
    fn include_and_macro_messages_land_in_the_editor() {
        let source = "m1\tMACRO\n\tLDA\t\\1\n\tENDM\n\tINCLUDE\tsub\\inc.asm\n\tm1\tx\n";
        let mut d = vec![
            Diagnostic {
                severity: Severity::Error,
                file: Some("inc.asm".into()),
                line: Some(2),
                message: "x".into(),
                editor_line: None,
            },
            Diagnostic {
                severity: Severity::Error,
                file: Some("m1".into()),
                line: Some(1),
                message: "Bad operand".into(),
                editor_line: None,
            },
        ];
        resolve_lines(&mut d, source);
        assert_eq!(d[0].editor_line, Some(4));
        assert_eq!(d[1].editor_line, Some(2));
    }

    #[test]
    fn decb_postamble() {
        let bin = [0, 0, 1, 0x10, 0, 0x12, 0xFF, 0, 0, 0x10, 0];
        assert_eq!(decb_entry(&bin), Some(0x1000));
        assert_eq!(decb_entry(&[0x12]), None);
    }

    #[test]
    fn options_to_args() {
        let o = Options {
            cpu: Cpu::M6809,
            format: Format::Srec,
            pragmas: vec!["6800compat".into(), "autobranchlength".into()],
            defines: vec!["DEBUG".into(), "RAM=$4000".into()],
            include_dirs: vec![PathBuf::from(r"C:\my incs")],
            extra_args: vec![],
        };
        assert_eq!(
            o.base_args(),
            vec![
                "--6809",
                "--pragma=6800compat,autobranchlength",
                "--define=DEBUG",
                "--define=RAM=$4000",
                r"--includedir=C:\my incs",
                "--format=srec"
            ]
        );
        let cmd = o.command_line(
            Path::new(r"C:\Programs\lwtools\lwasm.exe"),
            Path::new(r"C:\src\prog.asm"),
            Path::new(r"C:\src\prog.s19"),
            Some(Path::new(r"C:\src\prog.lst")),
        );
        assert!(cmd.contains(r#""--includedir=C:\my incs""#), "{cmd}");
        assert!(cmd.ends_with(r"--output=C:\src\prog.s19 C:\src\prog.asm"));
        assert_eq!(split_list("A=1, B;C  D"), vec!["A=1", "B", "C", "D"]);
        assert_eq!(
            split_dirs("C:\\a b; D:\\x\n"),
            vec![PathBuf::from("C:\\a b"), PathBuf::from("D:\\x")]
        );
        assert_eq!(Format::from_arg("ihex"), Some(Format::Ihex));
    }
}
