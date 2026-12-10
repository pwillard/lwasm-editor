//! The editor window: state and dialog-free actions.
//!
//! Every file and build action is a plain method (`load_source_from`,
//! `save_source_to`, `assemble_now`, `export_to`, `jump_to_line`, ...), so
//! tests and the GUI self-test drive exactly what the buttons do. Native
//! dialogs live only in thin wrappers in `view.rs`.

pub mod highlight;
mod tabs;
mod view;

pub use tabs::{include_names, normalized};

pub use view::{KEYS_HELP, SETTINGS_KEY};

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::mpsc;

use serde::{Deserialize, Serialize};

use crate::listing::{self, ByteRole, LineRecord, Symbol};
use crate::lwasm::{self, Cpu, Diagnostic, Format, Job, Options, Run, Severity};

pub const APP_NAME: &str = "LWASM Editor";
pub const SOURCE_EXTENSIONS: &[&str] = &["asm", "s", "a09", "src", "6809", "txt"];
const MAX_RECENT: usize = 8;
/// Assemble-as-you-type waits this long after the last keystroke.
const AUTO_ASSEMBLE_DELAY: f64 = 0.4;

pub const NEW_FILE_TEMPLATE: &str = "\
; New 6809 program for lwasm
;
\tORG\t$3F00
start\tLDX\t#msg\t\tpoint at the text
loop@\tLDA\t,X+\t\tnext character
\tBEQ\tdone@
\tJSR\t[$A002]\t\tCoCo ROM: print the character in A
\tBRA\tloop@
done@\tRTS
msg\tFCN\t/HELLO FROM LWASM/
\tEND\tstart
";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ResultTab {
    #[default]
    Problems,
    Listing,
    Symbols,
    Memory,
    Output,
}

/// Something the user asked for that must wait for the unsaved-changes question.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Pending {
    New,
    /// Open this file, or show the Open dialog when `None`.
    Open(Option<PathBuf>),
    /// Close the tab with this id.
    Close(u64),
    Quit,
}

/// (1-based line, byte range in the line, hint)
pub type SourceHint = (usize, std::ops::Range<usize>, crate::lint::Hint);

/// Saved between runs (eframe storage).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub lwasm_path: String,
    pub cpu: Cpu,
    pub compat_6800: bool,
    pub format: Format,
    pub pragmas: String,
    pub defines: String,
    pub include_dirs: String,
    pub extra_args: String,
    pub export_listing: bool,
    pub export_map: bool,
    pub export_symbols: bool,
    pub auto_assemble: bool,
    pub show_addresses: bool,
    pub show_cycles: bool,
    pub highlight_line: bool,
    /// Shade the label column and mark where the instruction field starts.
    pub field_guides: bool,
    pub show_help: bool,
    pub auto_indent: bool,
    pub font_size: f32,
    pub theme: String,
    pub recent: Vec<PathBuf>,
    /// Tabs open at the end of the last session.
    pub open_tabs: Vec<PathBuf>,
    pub active_tab: Option<PathBuf>,
    /// The tab that was assembled as you type.
    pub watched_tab: Option<PathBuf>,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            lwasm_path: String::new(),
            cpu: Cpu::M6809,
            compat_6800: false,
            format: Format::Decb,
            pragmas: String::new(),
            defines: String::new(),
            include_dirs: String::new(),
            extra_args: String::new(),
            export_listing: true,
            export_map: false,
            export_symbols: false,
            auto_assemble: true,
            show_addresses: true,
            show_cycles: true,
            highlight_line: true,
            field_guides: true,
            show_help: true,
            auto_indent: true,
            font_size: 14.0,
            theme: "system".into(),
            recent: Vec::new(),
            open_tabs: Vec::new(),
            active_tab: None,
            watched_tab: None,
        }
    }
}

#[derive(Debug, Default)]
pub struct FindState {
    pub open: bool,
    pub query: String,
    pub focus: bool,
    pub not_found: bool,
}

/// A background lwasm run for assemble-as-you-type.
pub(crate) struct BackgroundJob {
    generation: u64,
    rx: mpsc::Receiver<Run>,
}

/// One byte in the Memory tab.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MemoryCell {
    pub value: u8,
    pub role: ByteRole,
    /// 1-based editor line that produced the byte (the INCLUDE or macro
    /// call line for bytes from those).
    pub line: usize,
    /// The DECB execution address is here.
    pub entry: bool,
}

pub struct EditorApp {
    /// Parked tabs; the active tab's slot holds a placeholder (tabs.rs).
    pub(crate) tabs: Vec<tabs::Document>,
    pub(crate) active: usize,
    pub(crate) next_doc_id: u64,
    /// Id of the active tab (kept with the tab when it is parked).
    pub doc_id: u64,
    /// Options of the last run of this tab (re-run when they changed).
    pub(crate) last_options: Option<Options>,
    /// Bumped on every change to any tab text, path or option (include
    /// graph cache).
    pub(crate) content_rev: u64,
    pub(crate) include_cache: tabs::IncludeCache,
    /// Assemble as you type for new tabs when no tab has it.
    pub auto_default: bool,
    pub source: String,
    pub source_path: Option<PathBuf>,
    /// The file was read as Latin-1 and is written back that way.
    pub latin1: bool,
    /// The file had CRLF line ends (new files: CRLF).
    pub crlf: bool,

    // lwasm settings
    pub lwasm_path: String,
    pub lwasm_exe: Option<PathBuf>,
    pub lwasm_version: String,
    pub cpu: Cpu,
    pub compat_6800: bool,
    pub format: Format,
    pub pragmas_text: String,
    pub defines_text: String,
    pub include_dirs_text: String,
    pub extra_args_text: String,
    pub export_listing: bool,
    pub export_map: bool,
    pub export_symbols: bool,

    // results of the last run
    pub last_run: Option<Run>,
    pub diagnostics: Vec<Diagnostic>,
    pub line_records: Vec<LineRecord>,
    pub placed: Vec<(u32, u8, usize, ByteRole)>,
    pub symbols: Vec<Symbol>,
    pub listing: String,
    pub entry_point: Option<u16>,
    /// Sorted, deduplicated 1-based editor lines with errors / warnings.
    pub error_lines: Vec<usize>,
    pub warning_lines: Vec<usize>,
    /// The command for the last export, as it could be typed by hand.
    pub last_export_command: String,

    pub output_path_text: String,
    pub status: String,
    pub last_error: Option<String>,
    pub dirty: bool,
    /// True when the source or options changed since the last assembly.
    pub stale: bool,
    pub assembled_once: bool,
    pub auto_assemble: bool,
    pub show_addresses: bool,
    pub show_cycles: bool,
    pub highlight_line: bool,
    /// Shade the label column and mark where the instruction field starts.
    pub field_guides: bool,
    pub show_help: bool,
    pub auto_indent: bool,
    pub font_size: f32,
    pub theme: String,
    pub recent: Vec<PathBuf>,
    pub tab: ResultTab,
    pub find: FindState,
    pub symbol_filter: String,
    pub pending: Option<Pending>,
    /// Set by the self-test: never block on questions.
    pub unattended: bool,
    /// (line, column), 1-based, of the editor cursor.
    pub cursor: (usize, usize),
    /// Char range to select in the editor on the next frame.
    pub(crate) select_request: Option<(usize, usize)>,
    /// Line marked by the last jump, with the time it was first drawn.
    pub jump_mark: Option<(usize, Option<f64>)>,
    /// Frames in which the editor asks for the focus again after a jump.
    pub refocus_frames: u8,
    /// Memory tab rows drawn last frame: (row address, screen rect).
    #[doc(hidden)]
    pub memory_rows: Vec<(u32, eframe::egui::Rect)>,
    /// Gutter drawn last frame: (screen rect, row height). Self-test hover.
    #[doc(hidden)]
    pub gutter_rows: Option<(eframe::egui::Rect, f32)>,
    /// Whether the marked (jumped-to) line was inside the visible editor
    /// area last frame. Self-test only.
    #[doc(hidden)]
    pub jump_mark_visible: Option<bool>,
    /// Tab buttons drawn last frame (self-test clicks).
    #[doc(hidden)]
    pub tab_rects: Vec<eframe::egui::Rect>,
    /// Lint hints of the source, keyed by a hash of the text.
    hints_cache: std::cell::RefCell<Option<(u64, std::rc::Rc<Vec<SourceHint>>)>>,
    pub(crate) last_edit_time: Option<f64>,
    /// Bumped on every change that makes results stale.
    pub(crate) generation: u64,
    pub(crate) job: Option<BackgroundJob>,
    pub(crate) quit_confirmed: bool,
    pub show_keys: bool,
    pub show_options: bool,
    pub(crate) show_about: bool,
    pub(crate) goto_open: bool,
    pub(crate) goto_text: String,
    pub(crate) title_shown: String,
}

impl EditorApp {
    pub fn new(source: String) -> Self {
        let mut app = Self {
            tabs: vec![tabs::Document::blank()],
            active: 0,
            next_doc_id: 2,
            doc_id: 1,
            last_options: None,
            content_rev: 0,
            include_cache: Default::default(),
            auto_default: true,
            source,
            source_path: None,
            latin1: false,
            crlf: true,
            lwasm_path: String::new(),
            lwasm_exe: None,
            lwasm_version: String::new(),
            cpu: Cpu::M6809,
            compat_6800: false,
            format: Format::Decb,
            pragmas_text: String::new(),
            defines_text: String::new(),
            include_dirs_text: String::new(),
            extra_args_text: String::new(),
            export_listing: true,
            export_map: false,
            export_symbols: false,
            last_run: None,
            diagnostics: Vec::new(),
            line_records: Vec::new(),
            placed: Vec::new(),
            symbols: Vec::new(),
            listing: String::new(),
            entry_point: None,
            error_lines: Vec::new(),
            warning_lines: Vec::new(),
            last_export_command: String::new(),
            output_path_text: String::new(),
            status: "Ready".to_owned(),
            last_error: None,
            dirty: false,
            stale: true,
            assembled_once: false,
            auto_assemble: true,
            show_addresses: true,
            show_cycles: true,
            highlight_line: true,
            field_guides: true,
            show_help: true,
            auto_indent: true,
            font_size: 14.0,
            theme: "system".into(),
            recent: Vec::new(),
            tab: ResultTab::Problems,
            find: FindState::default(),
            symbol_filter: String::new(),
            pending: None,
            unattended: false,
            cursor: (1, 1),
            select_request: None,
            jump_mark: None,
            refocus_frames: 0,
            memory_rows: Vec::new(),
            gutter_rows: None,
            jump_mark_visible: None,
            tab_rects: Vec::new(),
            hints_cache: Default::default(),
            last_edit_time: None,
            generation: 0,
            job: None,
            quit_confirmed: false,
            show_keys: false,
            show_options: false,
            show_about: false,
            goto_open: false,
            goto_text: String::new(),
            title_shown: String::new(),
        };
        app.locate_lwasm();
        app
    }

    pub fn for_test() -> Self {
        let mut app = Self::new(String::new());
        app.unattended = true;
        app
    }

    pub fn apply_settings(&mut self, s: &Settings) {
        self.lwasm_path = s.lwasm_path.clone();
        self.cpu = s.cpu;
        self.compat_6800 = s.compat_6800;
        self.format = s.format;
        self.pragmas_text = s.pragmas.clone();
        self.defines_text = s.defines.clone();
        self.include_dirs_text = s.include_dirs.clone();
        self.extra_args_text = s.extra_args.clone();
        self.export_listing = s.export_listing;
        self.export_map = s.export_map;
        self.export_symbols = s.export_symbols;
        self.auto_assemble = s.auto_assemble;
        self.auto_default = s.auto_assemble;
        self.show_addresses = s.show_addresses;
        self.show_cycles = s.show_cycles;
        self.highlight_line = s.highlight_line;
        self.field_guides = s.field_guides;
        self.show_help = s.show_help;
        self.auto_indent = s.auto_indent;
        self.font_size = s.font_size.clamp(8.0, 32.0);
        self.theme = s.theme.clone();
        self.recent = s.recent.clone();
        self.recent.truncate(MAX_RECENT);
        self.locate_lwasm();
        self.invalidate();
    }

    pub fn settings(&self) -> Settings {
        let mut settings = Settings {
            lwasm_path: self.lwasm_path.clone(),
            cpu: self.cpu,
            compat_6800: self.compat_6800,
            format: self.format,
            pragmas: self.pragmas_text.clone(),
            defines: self.defines_text.clone(),
            include_dirs: self.include_dirs_text.clone(),
            extra_args: self.extra_args_text.clone(),
            export_listing: self.export_listing,
            export_map: self.export_map,
            export_symbols: self.export_symbols,
            auto_assemble: self.auto_default,
            show_addresses: self.show_addresses,
            show_cycles: self.show_cycles,
            highlight_line: self.highlight_line,
            field_guides: self.field_guides,
            show_help: self.show_help,
            auto_indent: self.auto_indent,
            font_size: self.font_size,
            theme: self.theme.clone(),
            recent: self.recent.clone(),
            ..Settings::default()
        };
        self.tab_settings(&mut settings);
        settings
    }

    // ----- lwasm --------------------------------------------------------

    /// Finds lwasm.exe (setting, beside the program, C:\Programs\lwtools,
    /// PATH) and reads its version.
    pub fn locate_lwasm(&mut self) {
        self.lwasm_exe = lwasm::find_lwasm(&self.lwasm_path);
        self.lwasm_version = match &self.lwasm_exe {
            Some(exe) => lwasm::version(exe).unwrap_or_else(|e| e),
            None => String::new(),
        };
    }

    /// The lwasm options from the toolbar and the Options window.
    pub fn options(&self) -> Options {
        let mut pragmas = Vec::new();
        if self.compat_6800 {
            pragmas.push("6800compat".to_owned());
        }
        for p in lwasm::split_list(&self.pragmas_text) {
            if !pragmas.iter().any(|q| q.eq_ignore_ascii_case(&p)) {
                pragmas.push(p);
            }
        }
        Options {
            cpu: self.cpu,
            format: self.format,
            pragmas,
            defines: lwasm::split_list(&self.defines_text),
            include_dirs: lwasm::split_dirs(&self.include_dirs_text),
            extra_args: self
                .extra_args_text
                .split_whitespace()
                .map(str::to_owned)
                .collect(),
        }
    }

    fn job(&self, output: Option<PathBuf>) -> Job {
        let configured = self.lwasm_path.trim();
        Job {
            exe: self.lwasm_exe.clone().unwrap_or_else(|| {
                PathBuf::from(if configured.is_empty() {
                    lwasm::DEFAULT_LWASM
                } else {
                    configured
                })
            }),
            options: self.options(),
            source: self.source.clone(),
            latin1: self.latin1,
            source_path: self.source_path.clone(),
            output,
            listing_copy: None,
            map_file: None,
            symbol_dump: None,
            overlays: self.overlays_for(self.active),
        }
    }

    /// The results no longer match the source or options.
    pub fn invalidate(&mut self) {
        self.content_rev += 1;
        self.stale = true;
        self.generation += 1;
    }

    // ----- build --------------------------------------------------------

    /// Runs lwasm now and waits for it (F7, export, tests).
    pub fn assemble_now(&mut self) {
        if let Some(why) = self.assemble_blocked() {
            self.status = why;
            return;
        }
        self.job = None;
        let run = lwasm::run(&self.job(None));
        self.apply_run(run);
    }

    /// Assemble from a button or key: also brings the useful tab forward.
    pub fn assemble_and_show(&mut self) {
        self.assemble_now();
        if self.error_count() > 0 {
            self.tab = ResultTab::Problems;
        }
    }

    /// Starts a background run (assemble as you type) unless one is going.
    pub(crate) fn start_background(&mut self) {
        if self.job.is_some() {
            return;
        }
        let job = self.job(None);
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            let _ = tx.send(lwasm::run(&job));
        });
        self.job = Some(BackgroundJob {
            generation: self.generation,
            rx,
        });
    }

    pub fn job_running(&self) -> bool {
        self.job.is_some()
    }

    /// Takes a finished background run. Returns true while one is running.
    pub(crate) fn poll_background(&mut self) -> bool {
        let Some(job) = &self.job else {
            return false;
        };
        match job.rx.try_recv() {
            Ok(run) => {
                let current = job.generation == self.generation;
                self.job = None;
                if current {
                    self.apply_run(run);
                }
                false
            }
            Err(mpsc::TryRecvError::Empty) => true,
            Err(mpsc::TryRecvError::Disconnected) => {
                self.job = None;
                false
            }
        }
    }

    fn apply_run(&mut self, run: Run) {
        let line_count = self.source.split('\n').count();
        self.line_records = listing::line_records(&run.listing, line_count, lwasm::is_main_tag);
        self.placed = listing::placed_bytes(&run.listing, lwasm::is_main_tag);
        self.symbols = run.listing.symbols.clone();
        self.listing = run.listing_text.clone();
        // DECB files always carry an execution address; it only means
        // something when END names one.
        self.entry_point =
            (self.format == Format::Decb && run.succeeded() && end_has_operand(&self.source))
                .then(|| lwasm::decb_entry(&run.output))
                .flatten();
        self.diagnostics = run.diagnostics.clone();
        if let Some(failure) = &run.failure {
            self.diagnostics.insert(
                0,
                Diagnostic {
                    severity: Severity::Error,
                    file: None,
                    line: None,
                    message: failure.clone(),
                    editor_line: None,
                },
            );
        }
        let lines_of = |severity: Severity| {
            let mut v: Vec<usize> = self
                .diagnostics
                .iter()
                .filter(|d| d.severity == severity)
                .filter_map(|d| d.editor_line)
                .collect();
            v.sort_unstable();
            v.dedup();
            v
        };
        self.error_lines = lines_of(Severity::Error);
        self.warning_lines = lines_of(Severity::Warning);
        self.stale = false;
        self.assembled_once = true;
        self.last_edit_time = None;
        let errors = self.error_count();
        self.last_error = self
            .diagnostics
            .iter()
            .find(|d| d.is_error())
            .map(ToString::to_string);
        self.status = if errors > 0 {
            format!(
                "Assembly failed: {errors} error{} (see Problems)",
                plural(errors)
            )
        } else {
            format!("Assembly succeeded: {}", self.summary())
        };
        self.last_run = Some(run);
        self.last_options = Some(self.options());
    }

    /// "18 bytes, $1000-$1011, entry $1000"
    pub fn summary(&self) -> String {
        summary_of(&self.placed, self.entry_point)
    }

    pub fn error_count(&self) -> usize {
        self.diagnostics.iter().filter(|d| d.is_error()).count()
    }

    pub fn warning_count(&self) -> usize {
        self.diagnostics.len() - self.error_count()
    }

    pub fn mark_edited(&mut self, now: f64) {
        self.dirty = true;
        self.invalidate();
        self.last_edit_time = Some(now);
        self.propagate_edit(now);
    }

    /// Starts assemble-as-you-type for the one tab that has it (or the file
    /// that includes that tab) when due. Returns seconds until it is due
    /// (or a short poll interval while lwasm runs).
    pub fn auto_assemble_tick(&mut self, now: f64) -> Option<f64> {
        let Some(tab) = self.watched_root() else {
            return self.poll_background().then_some(0.05);
        };
        self.with_tab(tab, |app| app.tick_this_tab(now))
    }

    fn tick_this_tab(&mut self, now: f64) -> Option<f64> {
        if self.poll_background() {
            return Some(0.05);
        }
        if self.assembled_once && self.last_options.as_ref() != Some(&self.options()) {
            self.invalidate();
        }
        if !self.stale {
            return None;
        }
        let due = self.last_edit_time.map_or(now, |t| t + AUTO_ASSEMBLE_DELAY);
        if now >= due {
            self.start_background();
            Some(0.05)
        } else {
            Some(due - now)
        }
    }

    // ----- files --------------------------------------------------------

    fn set_source_path(&mut self, path: &Path) {
        self.source_path = Some(path.to_owned());
        self.output_path_text = path
            .with_extension(self.format.extension())
            .display()
            .to_string();
        self.add_recent(path);
    }

    pub fn add_recent(&mut self, path: &Path) {
        self.recent.retain(|p| p != path);
        self.recent.insert(0, path.to_owned());
        self.recent.truncate(MAX_RECENT);
    }

    pub fn new_document(&mut self) {
        self.source = NEW_FILE_TEMPLATE.to_owned();
        self.source_path = None;
        self.latin1 = false;
        self.crlf = true;
        self.output_path_text.clear();
        self.dirty = false;
        self.clear_results();
        self.invalidate();
        self.status = "New program".into();
        self.select_request = Some((0, 0));
        if self.auto_assemble {
            self.assemble_now();
        }
    }

    fn clear_results(&mut self) {
        self.job = None;
        self.last_run = None;
        self.diagnostics.clear();
        self.line_records.clear();
        self.placed.clear();
        self.symbols.clear();
        self.listing.clear();
        self.entry_point = None;
        self.error_lines.clear();
        self.warning_lines.clear();
        self.last_error = None;
        self.assembled_once = false;
        self.jump_mark = None;
    }

    pub fn load_source_from(&mut self, path: &Path) -> Result<(), String> {
        let bytes =
            fs::read(path).map_err(|error| format!("cannot read {}: {error}", path.display()))?;
        let decoded = crate::text::decode(&bytes);
        self.source = decoded.text;
        self.latin1 = decoded.latin1;
        self.crlf = decoded.crlf;
        self.set_source_path(path);
        self.dirty = false;
        self.clear_results();
        self.invalidate();
        self.status = format!("Opened {}", path.display());
        self.select_request = Some((0, 0));
        if self.auto_assemble && self.assemble_blocked().is_none() {
            self.assemble_now();
            self.status = format!("Opened {} - {}", path.display(), self.short_result());
        }
        Ok(())
    }

    fn short_result(&self) -> String {
        match self.error_count() {
            0 => self.summary(),
            n => format!("{n} error{}", plural(n)),
        }
    }

    /// Writes the source with the line ends and encoding it was read with
    /// (new files: CRLF, UTF-8).
    pub fn save_source_to(&mut self, path: &Path) -> Result<(), String> {
        if path.as_os_str().is_empty() {
            return Err("source path is empty".to_owned());
        }
        let bytes = crate::text::encode(&self.source, self.latin1, self.crlf);
        fs::write(path, bytes)
            .map_err(|error| format!("cannot write {}: {error}", path.display()))?;
        let moved = self.source_path.as_deref() != Some(path);
        self.set_source_path(path);
        self.dirty = false;
        if moved {
            // INCLUDE files are searched beside the source.
            self.invalidate();
        }
        self.status = format!("Saved {}", path.display());
        Ok(())
    }

    pub fn set_format(&mut self, format: Format) {
        let previous_default = self
            .source_path
            .as_deref()
            .map(|path| path.with_extension(self.format.extension()));
        self.format = format;
        if (self.output_path_text.is_empty()
            || previous_default.as_deref() == Some(Path::new(&self.output_path_text)))
            && let Some(source_path) = self.source_path.as_deref()
        {
            self.output_path_text = source_path
                .with_extension(format.extension())
                .display()
                .to_string();
        }
        self.invalidate();
    }

    pub fn default_output_path(&self) -> Option<PathBuf> {
        (!self.output_path_text.is_empty()).then(|| PathBuf::from(&self.output_path_text))
    }

    /// Assembles the editor text into `path` (and the extra files chosen in
    /// Options: .lst, .map, .sym beside it).
    pub fn export_to(&mut self, path: &Path) -> Result<(), String> {
        if path.as_os_str().is_empty() {
            return Err("output path is empty".to_owned());
        }
        if path.is_dir() {
            return Err(format!("output path is a folder: {}", path.display()));
        }
        if let Some(why) = self.assemble_blocked() {
            return Err(why);
        }
        if self.stale || !self.assembled_once {
            self.assemble_now();
        }
        if let Some(error) = &self.last_error {
            return Err(format!("fix the errors before exporting (first: {error})"));
        }
        let mut job = self.job(Some(path.to_owned()));
        let mut extra = Vec::new();
        if self.export_listing {
            job.listing_copy = Some(path.with_extension("lst"));
            extra.push(".lst");
        }
        if self.export_map {
            job.map_file = Some(path.with_extension("map"));
            extra.push(".map");
        }
        if self.export_symbols {
            job.symbol_dump = Some(path.with_extension("sym"));
            extra.push(".sym");
        }
        let run = lwasm::run(&job);
        if let Some(failure) = &run.failure {
            return Err(failure.clone());
        }
        if !run.succeeded() {
            let first = run
                .diagnostics
                .iter()
                .find(|d| d.is_error())
                .map(ToString::to_string)
                .unwrap_or_else(|| format!("exit code {:?}", run.exit_code));
            return Err(format!("lwasm failed: {first}"));
        }
        if !path.is_file() {
            return Err(format!("lwasm did not write {}", path.display()));
        }
        let size = fs::metadata(path).map(|m| m.len()).unwrap_or(0);
        if let Some(source) = &self.source_path {
            self.last_export_command =
                job.options
                    .command_line(&job.exe, source, path, job.listing_copy.as_deref());
        }
        self.output_path_text = path.display().to_string();
        self.status = format!(
            "Exported {} ({}, {size} bytes{}{})",
            path.display(),
            self.format.arg(),
            if extra.is_empty() { "" } else { ", also " },
            extra.join(" ")
        );
        Ok(())
    }

    pub(crate) fn show_error(&mut self, result: Result<(), String>) {
        if let Err(error) = result {
            self.status = error.clone();
            self.last_error = Some(error);
        }
    }

    pub fn source_name(&self) -> String {
        self.source_path
            .as_deref()
            .and_then(|path| path.file_name())
            .and_then(|name| name.to_str())
            .unwrap_or("Untitled")
            .to_owned()
    }

    pub fn window_title(&self) -> String {
        format!(
            "{}{} - {APP_NAME}",
            self.source_name(),
            if self.dirty { " *" } else { "" }
        )
    }

    /// Run `action` now, or ask first when it would lose unsaved changes
    /// (closing a changed tab, quitting). New and Open add tabs, so they
    /// never ask.
    pub fn request(&mut self, action: Pending) -> Option<Pending> {
        let ask_for = match &action {
            Pending::New | Pending::Open(_) => None,
            Pending::Close(id) => self.tab_index_of_id(*id).filter(|&i| self.tab_dirty(i)),
            Pending::Quit => self.first_dirty_tab(),
        };
        match ask_for {
            Some(i) if !self.unattended => {
                self.switch_to(i);
                self.pending = Some(action);
                None
            }
            _ => Some(action),
        }
    }

    // ----- help bar -------------------------------------------------------

    /// Text of a 1-based source line.
    pub fn line_text(&self, line: usize) -> &str {
        self.source
            .split('\n')
            .nth(line.saturating_sub(1))
            .unwrap_or("")
    }

    pub fn current_line_info(&self) -> crate::reference::LineInfo {
        crate::reference::line_info(self.line_text(self.cursor.0))
    }

    /// Label and name checks for the whole source (cached).
    pub fn hints(&self) -> std::rc::Rc<Vec<SourceHint>> {
        use std::hash::{Hash, Hasher};
        let mut hasher = std::collections::hash_map::DefaultHasher::new();
        self.source.hash(&mut hasher);
        let key = hasher.finish();
        if let Some((k, hints)) = &*self.hints_cache.borrow()
            && *k == key
        {
            return hints.clone();
        }
        let hints = std::rc::Rc::new(crate::lint::source_hints(&self.source));
        *self.hints_cache.borrow_mut() = Some((key, hints.clone()));
        hints
    }

    /// Hints for 1-based `line`.
    pub fn line_hints(&self, line: usize) -> Vec<crate::lint::Hint> {
        self.hints()
            .iter()
            .filter(|h| h.0 == line)
            .map(|h| h.2.clone())
            .collect()
    }

    /// For a line with a label: (name, value from the last assembly, lines
    /// that use it).
    pub fn label_at(&self, line: usize) -> Option<(String, Option<u32>, Vec<usize>)> {
        let text = self.line_text(line);
        let f = crate::text::fields(text);
        let name = crate::lint::label_name(f.label(text)?).to_owned();
        if name.is_empty() {
            return None;
        }
        let value = (!self.stale)
            .then(|| {
                self.symbols
                    .iter()
                    .find(|s| s.name == name)
                    .map(|s| s.value)
            })
            .flatten();
        let uses = crate::lint::uses_of(&self.source, &name);
        Some((name, value, uses))
    }

    /// Insert a line break at char `at` (replacing chars `at..end`) with no
    /// indent: the new line starts in column 1, the label field.
    pub fn break_to_label_line(&mut self, at: usize, end: usize) -> usize {
        let byte = |s: &str, c: usize| s.char_indices().nth(c).map_or(s.len(), |(b, _)| b);
        let (from, to) = (byte(&self.source, at), byte(&self.source, end.max(at)));
        self.source.replace_range(from..to, "\n");
        at + 1
    }

    /// CPU in force on the cursor line (PRAGMA 6809/6309 lines win over
    /// the toolbar), and the line that set it.
    pub fn cpu_at_cursor(&self) -> (Cpu, Option<usize>) {
        crate::reference::cpu_at_line(&self.source, self.cursor.0, self.cpu)
    }

    /// The first PRAGMA/OPT line that sets 6809 or 6309, if any.
    pub fn source_cpu_line(&self) -> Option<(usize, Cpu)> {
        self.source
            .split('\n')
            .enumerate()
            .find_map(|(i, t)| crate::reference::pragma_cpu(t).map(|c| (i + 1, c)))
    }

    /// Bytes the cursor line assembled to, if the result is current.
    pub fn current_line_bytes(&self) -> Option<&[u8]> {
        if self.stale {
            return None;
        }
        self.line_records
            .get(self.cursor.0.wrapping_sub(1))
            .filter(|r| !r.bytes.is_empty() && !r.expanded)
            .map(|r| r.bytes.as_slice())
    }

    /// Cycle count lwasm listed for the cursor line.
    pub fn current_line_cycles(&self) -> Option<&str> {
        if self.stale {
            return None;
        }
        self.line_records
            .get(self.cursor.0.wrapping_sub(1))
            .and_then(|r| r.cycles.as_deref())
    }

    /// After Enter at `char_index` (start of a new, empty line), indent it
    /// like the code above. Returns the new cursor position.
    pub fn auto_indent_at(&mut self, char_index: usize) -> Option<usize> {
        let byte = self
            .source
            .char_indices()
            .nth(char_index)
            .map_or(self.source.len(), |(b, _)| b);
        let before = &self.source[..byte];
        if !before.ends_with('\n') {
            return None;
        }
        let rest = &self.source[byte..];
        let rest_of_line = rest.split('\n').next().unwrap_or("");
        if !rest_of_line.trim_end_matches('\r').is_empty() {
            return None;
        }
        let indent = new_line_indent(before);
        self.source.insert_str(byte, &indent);
        Some(char_index + indent.chars().count())
    }

    // ----- navigation ----------------------------------------------------

    /// Char index of the start of 1-based `line` and of its end.
    /// Put the text cursor at (line, column), both 1-based, without the
    /// jump marker. Used by the screenshot script.
    pub fn place_cursor(&mut self, line: usize, column: usize) -> bool {
        match self.line_char_range(line) {
            Some((start, end)) => {
                let at = (start + column.saturating_sub(1)).min(end);
                self.select_request = Some((at, at));
                self.jump_mark = None;
                self.cursor = (line, column);
                self.refocus_frames = 3;
                true
            }
            None => false,
        }
    }

    pub fn line_char_range(&self, line: usize) -> Option<(usize, usize)> {
        let mut start = 0;
        for (index, text) in self.source.split('\n').enumerate() {
            let len = text.chars().count();
            if index + 1 == line {
                return Some((start, start + len));
            }
            start += len + 1;
        }
        None
    }

    /// Select a whole line in the editor and scroll to it.
    pub fn jump_to_line(&mut self, line: usize) -> bool {
        match self.line_char_range(line) {
            Some(range) => {
                self.select_request = Some(range);
                self.jump_mark = Some((line, None));
                self.cursor = (line, 1);
                self.refocus_frames = 3;
                true
            }
            None => false,
        }
    }

    /// Line where a symbol is defined (label in column 1; for local labels
    /// such as `loop@` that appear more than once: the first one).
    pub fn definition_line(&self, name: &str) -> Option<usize> {
        // Struct fields (var.field) are defined by their variable.
        let base = name.split('.').next().unwrap_or(name);
        self.source
            .split('\n')
            .position(|text| {
                let f = crate::text::fields(text);
                f.label(text)
                    .map(|l| l.trim_end_matches(':'))
                    .is_some_and(|l| l == name || l == base)
            })
            .map(|index| index + 1)
    }

    /// Case-insensitive search from char index `from`, wrapping around.
    pub fn find_next(&self, query: &str, from: usize) -> Option<(usize, usize)> {
        if query.is_empty() {
            return None;
        }
        let hay: Vec<char> = self.source.chars().flat_map(char::to_lowercase).collect();
        let needle: Vec<char> = query.chars().flat_map(char::to_lowercase).collect();
        let (hay, needle) = if hay.len() == self.source.chars().count() {
            (hay, needle)
        } else {
            (self.source.chars().collect(), query.chars().collect())
        };
        if needle.len() > hay.len() {
            return None;
        }
        let matches_at = |i: usize| hay[i..i + needle.len()] == needle[..];
        let last = hay.len() - needle.len();
        (from.min(last + 1)..=last)
            .chain(0..from.min(last + 1))
            .find(|&i| matches_at(i))
            .map(|i| (i, i + needle.len()))
    }

    /// Converts a char index into a 1-based (line, column).
    pub fn line_col(&self, char_index: usize) -> (usize, usize) {
        let mut line = 1;
        let mut col = 1;
        for c in self.source.chars().take(char_index) {
            if c == '\n' {
                line += 1;
                col = 1;
            } else {
                col += 1;
            }
        }
        (line, col)
    }

    /// Text for the address/bytes gutter of one line: `1000 8612`,
    /// `= 0040` for EQU values, `100C 010203..` (more bytes).
    pub fn gutter_bytes(&self, line: usize) -> String {
        let Some(record) = self
            .line_records
            .get(line.wrapping_sub(1))
            .filter(|r| r.line == line)
        else {
            return String::new();
        };
        if record.bytes.is_empty() {
            return match record.value {
                Some(value) => format!("= {value:04X}"),
                None => String::new(),
            };
        }
        let address = record
            .address
            .map(|a| format!("{a:04X}"))
            .unwrap_or_default();
        let mut hex: Vec<String> = record
            .bytes
            .iter()
            .take(4)
            .map(|b| format!("{b:02X}"))
            .collect();
        if record.bytes.len() > 4 {
            hex[3] = "..".into();
        }
        format!("{address:<4} {}", hex.join(""))
    }

    /// Hover text for the gutter of one line: what the `= value` or the
    /// address and bytes mean, in full.
    pub fn gutter_tooltip(&self, line: usize) -> Option<String> {
        if (self.stale && !self.active_is_live()) || self.assemble_blocked().is_some() {
            return None;
        }
        let record = self
            .line_records
            .get(line.wrapping_sub(1))
            .filter(|r| r.line == line)?;
        if record.bytes.is_empty() {
            let short = record.value?;
            let text = self.line_text(line);
            let label = crate::text::fields(text)
                .label(text)
                .map(|l| l.trim_end_matches(':').to_owned());
            // The listing shows only 16 bits; the symbol table has the rest.
            let value = label
                .as_deref()
                .and_then(|name| self.symbols.iter().find(|s| s.name == name))
                .map_or(short, |s| s.value);
            let name = label.unwrap_or_else(|| "The value".into());
            return Some(format!(
                "{name} = ${value:04X} ({value} decimal)\n\
                 A value, not code: this line puts no bytes in memory."
            ));
        }
        let hex: Vec<String> = record.bytes.iter().map(|b| format!("{b:02X}")).collect();
        let n = record.bytes.len();
        let mut text = match record.address {
            Some(a) => format!("Address ${a:04X}: {n} byte{}", plural(n)),
            None => format!("{n} byte{}", plural(n)),
        };
        text.push_str(&format!("\n{}", hex.join(" ")));
        if record.expanded {
            text.push_str("\n(including the INCLUDE file or macro expansion)");
        } else if let Some(c) = &record.cycles {
            text.push_str(&format!("\n{c} clock cycles"));
        }
        Some(text)
    }

    /// Cycle count for the gutter, e.g. `2` or `4+1`.
    pub fn gutter_cycles(&self, line: usize) -> String {
        self.line_records
            .get(line.wrapping_sub(1))
            .filter(|r| r.line == line && !r.expanded)
            .and_then(|r| r.cycles.clone())
            .unwrap_or_default()
    }

    /// Memory dump rows of 8 bytes: (row address, cells).
    pub fn memory_cells(&self) -> Vec<(u32, [Option<MemoryCell>; 8])> {
        let mut rows: std::collections::BTreeMap<u32, [Option<MemoryCell>; 8]> = Default::default();
        for &(address, value, line, role) in &self.placed {
            rows.entry(address & !7).or_insert([None; 8])[(address & 7) as usize] =
                Some(MemoryCell {
                    value,
                    role,
                    line,
                    entry: self.entry_point.map(u32::from) == Some(address),
                });
        }
        rows.into_iter().collect()
    }
}

/// "18 bytes, $1000-$1011, entry $1000"
pub fn summary_of(placed: &[(u32, u8, usize, ByteRole)], entry: Option<u16>) -> String {
    let count = placed.len();
    let mut text = format!("{count} byte{}", plural(count));
    if let (Some(low), Some(high)) = (
        placed.iter().map(|p| p.0).min(),
        placed.iter().map(|p| p.0).max(),
    ) {
        text.push_str(&format!(", ${low:04X}-${high:04X}"));
    }
    if let Some(entry) = entry {
        text.push_str(&format!(", entry ${entry:04X}"));
    }
    text
}

/// Does the source's END line name an execution address?
pub fn end_has_operand(source: &str) -> bool {
    source.split('\n').any(|text| {
        let f = crate::text::fields(text);
        f.opcode(text)
            .is_some_and(|o| o.eq_ignore_ascii_case("END"))
            && f.operand.is_some()
    })
}

/// Memory tab row layout: `AAAA  b0 b1 .. b7  ascii`. Which of the eight
/// cells the character at `column` belongs to, if any.
pub fn memory_cell_at_column(column: usize) -> Option<usize> {
    const HEX: usize = 6; // "AAAA  "
    const ASCII: usize = HEX + 8 * 3 + 1;
    match column {
        c if (HEX..HEX + 8 * 3).contains(&c) => Some((c - HEX) / 3),
        c if (ASCII..ASCII + 8).contains(&c) => Some(c - ASCII),
        _ => None,
    }
}

/// Indentation for a new line: the instruction column of the nearest code
/// line above (its leading blanks, or a tab after a label).
pub fn new_line_indent(before: &str) -> String {
    let above = before.strip_suffix('\n').unwrap_or(before);
    for line in above.rsplit('\n') {
        let line = line.trim_end_matches('\r');
        if line.trim().is_empty() || line.starts_with(['*', ';', '#']) {
            continue;
        }
        if line.starts_with([' ', '\t']) {
            let n = line.len() - line.trim_start_matches([' ', '\t']).len();
            return line[..n].to_owned();
        }
        let label_end = line.find([' ', '\t']).unwrap_or(line.len());
        let gap = &line[label_end..];
        let gap = &gap[..gap.len() - gap.trim_start_matches([' ', '\t']).len()];
        let label_only = label_end + gap.len() == line.len();
        if label_only || gap.contains('\t') {
            return "\t".to_owned();
        }
        return " ".repeat(label_end + gap.len());
    }
    "\t".to_owned()
}

/// Expands tabs to 8-column stops (for read-only views like the listing).
pub fn expand_tabs(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut column = 0;
    for c in text.chars() {
        match c {
            '\t' => {
                let next = (column / highlight::TAB_STOP + 1) * highlight::TAB_STOP;
                out.extend(std::iter::repeat_n(' ', next - column));
                column = next;
            }
            '\n' => {
                out.push(c);
                column = 0;
            }
            '\r' => {}
            _ => {
                out.push(c);
                column += 1;
            }
        }
    }
    out
}

pub(crate) fn plural(n: usize) -> &'static str {
    if n == 1 { "" } else { "s" }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn indent_follows_code_above() {
        assert_eq!(new_line_indent("start\tLDA\t#1\n"), "\t");
        assert_eq!(new_line_indent("    NOP\n"), "    ");
        assert_eq!(new_line_indent("x   NOP\n* c\n"), "    ");
    }

    #[test]
    fn memory_columns() {
        assert_eq!(memory_cell_at_column(6), Some(0));
        assert_eq!(memory_cell_at_column(8), Some(0));
        assert_eq!(memory_cell_at_column(9), Some(1));
        assert_eq!(memory_cell_at_column(31), Some(0));
        assert_eq!(memory_cell_at_column(3), None);
    }

    #[test]
    fn settings_round_trip_and_options() {
        let mut app = EditorApp::for_test();
        app.compat_6800 = true;
        app.pragmas_text = "autobranchlength, 6800compat".into();
        app.defines_text = "DEBUG RAM=$4000".into();
        let o = app.options();
        assert_eq!(o.pragmas, vec!["6800compat", "autobranchlength"]);
        assert_eq!(o.defines, vec!["DEBUG", "RAM=$4000"]);
        let s = app.settings();
        let mut other = EditorApp::for_test();
        other.apply_settings(&s);
        assert_eq!(other.settings(), s);
    }

    #[test]
    fn gutter_text() {
        let mut app = EditorApp::for_test();
        app.source = "a\nb\nc\n".into();
        app.line_records = vec![
            LineRecord {
                line: 1,
                value: Some(0x40),
                ..Default::default()
            },
            LineRecord {
                line: 2,
                address: Some(0x1000),
                bytes: vec![0x86, 0x12],
                cycles: Some("2".into()),
                ..Default::default()
            },
            LineRecord {
                line: 3,
                address: Some(0x1002),
                bytes: vec![1, 2, 3, 4, 5],
                ..Default::default()
            },
        ];
        assert_eq!(app.gutter_bytes(1), "= 0040");
        assert_eq!(app.gutter_bytes(2), "1000 8612");
        assert_eq!(app.gutter_bytes(3), "1002 010203..");
        assert_eq!(app.gutter_cycles(2), "2");
        app.source = "COUNT\tEQU\t$12345\nb\nc\n".into();
        app.stale = false;
        app.symbols = vec![Symbol {
            name: "COUNT".into(),
            value: 0x12345,
            flags: "G".into(),
        }];
        let tip = app.gutter_tooltip(1).unwrap();
        assert!(tip.starts_with("COUNT = $12345 (74565 decimal)"), "{tip}");
        let tip = app.gutter_tooltip(2).unwrap();
        assert!(
            tip.contains("Address $1000: 2 bytes\n86 12\n2 clock cycles"),
            "{tip}"
        );
        assert_eq!(app.gutter_tooltip(4), None);
    }
}
