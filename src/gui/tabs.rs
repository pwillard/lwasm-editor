//! Several source files in tabs (experimental, branch `tabs-experiment`).
//!
//! The active tab lives in the ordinary `EditorApp` fields, so every
//! existing method works on it unchanged. The other tabs are parked in
//! `EditorApp::tabs` as [`Document`]s; switching swaps the fields. The slot
//! of the active tab in `tabs` holds a blank placeholder.
//!
//! Rules (from the user):
//! - Assemble as you type is on for one tab at most.
//! - A tab whose file is INCLUDEd (INCLUDE or USE) by another open tab
//!   cannot be assembled itself: assemble the file that includes it. Its
//!   edits re-run that file when it is the one assembled as you type, and
//!   unsaved include tabs are handed to lwasm as they are in the editor.

use std::cell::RefCell;
use std::path::{Component, Path, PathBuf};

use super::{BackgroundJob, EditorApp, NEW_FILE_TEMPLATE, Settings, plural};
use crate::listing::{ByteRole, LineRecord, Symbol};
use crate::lwasm::{self, Diagnostic, Options, Run};

macro_rules! per_document {
    ($($field:ident : $ty:ty = $default:expr),* $(,)?) => {
        /// One parked (inactive) editor tab.
        pub(crate) struct Document {
            $(pub(crate) $field: $ty,)*
        }

        impl Document {
            pub(crate) fn blank() -> Self {
                Self { $($field: $default,)* }
            }
        }

        impl EditorApp {
            /// Exchange the active-document fields with `doc`.
            fn swap_document(&mut self, doc: &mut Document) {
                $(std::mem::swap(&mut self.$field, &mut doc.$field);)*
            }
        }
    };
}

per_document! {
    doc_id: u64 = 0,
    source: String = String::new(),
    source_path: Option<PathBuf> = None,
    latin1: bool = false,
    crlf: bool = true,
    last_run: Option<Run> = None,
    diagnostics: Vec<Diagnostic> = Vec::new(),
    line_records: Vec<LineRecord> = Vec::new(),
    placed: Vec<(u32, u8, usize, ByteRole)> = Vec::new(),
    symbols: Vec<Symbol> = Vec::new(),
    listing: String = String::new(),
    entry_point: Option<u16> = None,
    error_lines: Vec<usize> = Vec::new(),
    warning_lines: Vec<usize> = Vec::new(),
    last_export_command: String = String::new(),
    output_path_text: String = String::new(),
    last_error: Option<String> = None,
    dirty: bool = false,
    stale: bool = true,
    assembled_once: bool = false,
    auto_assemble: bool = false,
    cursor: (usize, usize) = (1, 1),
    select_request: Option<(usize, usize)> = None,
    jump_mark: Option<(usize, Option<f64>)> = None,
    last_edit_time: Option<f64> = None,
    generation: u64 = 0,
    job: Option<BackgroundJob> = None,
    last_options: Option<Options> = None,
}

/// Which open tab INCLUDEs which (built from the tab texts; cached until
/// something changes).
#[derive(Debug, Clone, Default)]
pub(crate) struct IncludeGraph {
    /// Per tab: the tabs it includes, with the file name as written.
    children: Vec<Vec<(usize, String)>>,
    /// Per tab: the first open tab that includes it.
    parent: Vec<Option<usize>>,
}

pub(crate) type IncludeCache = RefCell<Option<(u64, IncludeGraph)>>;

/// Path for comparing files: `.` and `..` resolved, `\` separators, lower
/// case (Windows file names ignore case).
pub fn normalized(path: &Path) -> String {
    let mut parts: Vec<String> = Vec::new();
    let mut prefix = String::new();
    for component in path.components() {
        match component {
            Component::Prefix(p) => prefix = p.as_os_str().to_string_lossy().into_owned(),
            Component::RootDir => prefix.push('\\'),
            Component::CurDir => {}
            Component::ParentDir => {
                parts.pop();
            }
            Component::Normal(n) => parts.push(n.to_string_lossy().into_owned()),
        }
    }
    (prefix + &parts.join("\\")).to_lowercase()
}

/// File names from the INCLUDE and USE lines of a source (INCLUDEBIN is
/// binary data, not source).
pub fn include_names(source: &str) -> Vec<String> {
    source
        .split('\n')
        .filter_map(|line| {
            let line = line.trim_end_matches('\r');
            let fields = crate::text::fields(line);
            let opcode = fields.opcode(line)?;
            if !(opcode.eq_ignore_ascii_case("INCLUDE") || opcode.eq_ignore_ascii_case("USE")) {
                return None;
            }
            let name = line[fields.operand.clone()?].trim();
            let name = name
                .strip_prefix('"')
                .and_then(|n| n.strip_suffix('"'))
                .unwrap_or(name);
            (!name.is_empty()).then(|| name.to_owned())
        })
        .collect()
}

impl EditorApp {
    // ----- tab access ------------------------------------------------------

    pub fn tab_count(&self) -> usize {
        self.tabs.len()
    }

    pub fn active_tab(&self) -> usize {
        self.active
    }

    fn doc_field<'a, T>(
        &'a self,
        i: usize,
        active: impl FnOnce(&'a Self) -> T,
        parked: impl FnOnce(&'a Document) -> T,
    ) -> T {
        if i == self.active {
            active(self)
        } else {
            parked(&self.tabs[i])
        }
    }

    pub fn tab_path(&self, i: usize) -> Option<&Path> {
        self.doc_field(
            i,
            |a| a.source_path.as_deref(),
            |d| d.source_path.as_deref(),
        )
    }

    pub fn tab_source(&self, i: usize) -> &str {
        self.doc_field(i, |a| a.source.as_str(), |d| d.source.as_str())
    }

    pub fn tab_dirty(&self, i: usize) -> bool {
        self.doc_field(i, |a| a.dirty, |d| d.dirty)
    }

    pub fn tab_watched(&self, i: usize) -> bool {
        self.doc_field(i, |a| a.auto_assemble, |d| d.auto_assemble)
    }

    pub fn tab_id(&self, i: usize) -> u64 {
        self.doc_field(i, |a| a.doc_id, |d| d.doc_id)
    }

    fn tab_latin1(&self, i: usize) -> bool {
        self.doc_field(i, |a| a.latin1, |d| d.latin1)
    }

    pub fn tab_name(&self, i: usize) -> String {
        self.tab_path(i)
            .and_then(Path::file_name)
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| "Untitled".into())
    }

    pub fn tab_index_of_id(&self, id: u64) -> Option<usize> {
        (0..self.tabs.len()).find(|&i| self.tab_id(i) == id)
    }

    pub fn tab_index_of_path(&self, path: &Path) -> Option<usize> {
        let wanted = normalized(path);
        (0..self.tabs.len()).find(|&i| self.tab_path(i).is_some_and(|p| normalized(p) == wanted))
    }

    /// The editor text box of the active tab (its own undo history).
    pub fn editor_id(&self) -> eframe::egui::Id {
        eframe::egui::Id::unique(("lwasm-source-editor", self.doc_id))
    }

    // ----- switching ---------------------------------------------------------

    /// Make tab `j` the active one (no side effects).
    fn swap_in(&mut self, j: usize) {
        if j == self.active || j >= self.tabs.len() {
            return;
        }
        let a = self.active;
        let mut parked = std::mem::replace(&mut self.tabs[a], Document::blank());
        self.swap_document(&mut parked); // fields: placeholder; parked: tab a
        self.tabs[a] = parked;
        let mut wanted = std::mem::replace(&mut self.tabs[j], Document::blank());
        self.swap_document(&mut wanted); // fields: tab j; wanted: placeholder
        self.tabs[j] = wanted;
        self.active = j;
    }

    /// Run `f` with tab `i` active, then switch back.
    pub(crate) fn with_tab<R>(&mut self, i: usize, f: impl FnOnce(&mut Self) -> R) -> R {
        let back = self.active;
        self.swap_in(i);
        let result = f(self);
        self.swap_in(back);
        result
    }

    /// Show tab `i`.
    pub fn switch_to(&mut self, i: usize) {
        if i >= self.tabs.len() {
            return;
        }
        self.swap_in(i);
        self.refocus_frames = 3;
        // Options changed while it was parked?
        if self.assembled_once && self.last_options.as_ref() != Some(&self.options()) {
            self.invalidate();
        }
        if !self.assembled_once && self.assemble_blocked().is_none() && !self.auto_assemble {
            self.assemble_now();
        }
    }

    pub fn next_tab(&mut self, step: isize) {
        let n = self.tabs.len() as isize;
        if n > 1 {
            self.switch_to((self.active as isize + step).rem_euclid(n) as usize);
        }
    }

    // ----- opening and closing -------------------------------------------------

    fn push_tab(&mut self) -> usize {
        let mut doc = Document::blank();
        doc.doc_id = self.next_doc_id;
        self.next_doc_id += 1;
        self.tabs.push(doc);
        self.content_rev += 1;
        let i = self.tabs.len() - 1;
        self.swap_in(i);
        self.refocus_frames = 3;
        i
    }

    /// A new tab with the sample program.
    pub fn new_tab(&mut self) {
        let watch = self.watched_tab().is_none() && self.auto_default;
        self.push_tab();
        self.auto_assemble = watch;
        self.new_document();
    }

    /// The active tab is an untouched "Untitled" one that may be reused:
    /// only when it is the only tab. With files open, a file opened or
    /// dropped always gets a tab of its own.
    fn active_is_pristine(&self) -> bool {
        self.tabs.len() == 1
            && self.source_path.is_none()
            && !self.dirty
            && (self.source.is_empty() || self.source == NEW_FILE_TEMPLATE)
    }

    /// Open a file in a tab: switch to it when it is open already, reuse an
    /// untouched Untitled tab, or add a tab.
    pub fn open_file(&mut self, path: &Path) -> Result<(), String> {
        if let Some(i) = self.tab_index_of_path(path) {
            self.switch_to(i);
            self.status = format!("{} is open already", self.tab_name(i));
            return Ok(());
        }
        let added = if self.active_is_pristine() {
            None
        } else {
            let watch = self.watched_tab().is_none() && self.auto_default;
            let back = self.active;
            self.push_tab();
            self.auto_assemble = watch;
            Some(back)
        };
        if let Err(error) = self.load_source_from(path) {
            if let Some(back) = added {
                self.remove_active_tab(back);
            }
            return Err(error);
        }
        self.content_rev += 1;
        if !self.assembled_once && self.assemble_blocked().is_none() {
            self.assemble_now();
        }
        Ok(())
    }

    /// Drop the active tab and show `next` (an index from before removal).
    fn remove_active_tab(&mut self, next: usize) {
        let gone = self.active;
        // The fields hold the closed tab; its slot holds the placeholder.
        self.tabs.remove(gone);
        let mut next = if next > gone { next - 1 } else { next };
        next = next.min(self.tabs.len() - 1);
        let mut doc = std::mem::replace(&mut self.tabs[next], Document::blank());
        self.swap_document(&mut doc);
        self.tabs[next] = Document::blank();
        self.active = next;
        self.content_rev += 1;
        self.refocus_frames = 3;
    }

    /// Close tab `i` without asking. The last tab becomes a new Untitled one.
    pub fn close_tab_now(&mut self, i: usize) {
        if i >= self.tabs.len() {
            return;
        }
        let name = self.tab_name(i);
        // The file that includes this tab used its text; re-run it.
        let root = self.root_of(i);
        let root_id = (root != i).then(|| self.tab_id(root));
        if self.tabs.len() == 1 {
            self.auto_assemble = self.auto_default;
            self.new_document();
            self.status = format!("Closed {name}");
            return;
        }
        if i == self.active {
            let next = if i + 1 < self.tabs.len() {
                i + 1
            } else {
                i - 1
            };
            self.remove_active_tab(next);
        } else {
            self.tabs.remove(i);
            if i < self.active {
                self.active -= 1;
            }
            self.content_rev += 1;
        }
        if let Some(root) = root_id.and_then(|id| self.tab_index_of_id(id)) {
            self.with_tab(root, |app| {
                app.invalidate();
                app.last_edit_time = None;
            });
        }
        self.status = format!("Closed {name}");
    }

    /// First tab with unsaved changes.
    pub fn first_dirty_tab(&self) -> Option<usize> {
        (0..self.tabs.len()).find(|&i| self.tab_dirty(i))
    }

    // ----- includes ------------------------------------------------------------

    pub(crate) fn include_graph(&self) -> IncludeGraph {
        if let Some((rev, graph)) = &*self.include_cache.borrow()
            && *rev == self.content_rev
        {
            return graph.clone();
        }
        let n = self.tabs.len();
        let paths: Vec<Option<String>> = (0..n).map(|i| self.tab_path(i).map(normalized)).collect();
        let dirs = lwasm::split_dirs(&self.include_dirs_text);
        let mut graph = IncludeGraph {
            children: vec![Vec::new(); n],
            parent: vec![None; n],
        };
        for i in 0..n {
            let Some(base) = self.tab_path(i).and_then(Path::parent) else {
                continue;
            };
            for name in include_names(self.tab_source(i)) {
                // lwasm's order: beside the including file, then -I folders.
                let candidates =
                    std::iter::once(base.join(&name)).chain(dirs.iter().map(|d| d.join(&name)));
                let mut found = None;
                for candidate in candidates {
                    let key = normalized(&candidate);
                    if let Some(j) = paths.iter().position(|p| p.as_deref() == Some(&key)) {
                        found = Some(j);
                        break;
                    }
                    if candidate.is_file() {
                        break; // a file on disk that is not open
                    }
                }
                if let Some(j) = found.filter(|&j| j != i) {
                    graph.children[i].push((j, name));
                    if graph.parent[j].is_none() {
                        graph.parent[j] = Some(i);
                    }
                }
            }
        }
        *self.include_cache.borrow_mut() = Some((self.content_rev, graph.clone()));
        graph
    }

    /// The open tab that INCLUDEs tab `i`, if any.
    pub fn tab_included_by(&self, i: usize) -> Option<usize> {
        self.include_graph().parent.get(i).copied().flatten()
    }

    /// The outermost open file that (through INCLUDEs) contains tab `i`.
    pub fn root_of(&self, i: usize) -> usize {
        let graph = self.include_graph();
        let mut at = i;
        for _ in 0..graph.parent.len() {
            match graph.parent.get(at).copied().flatten() {
                Some(p) if p != i => at = p,
                _ => break,
            }
        }
        at
    }

    /// Why the active tab cannot be assembled: another open tab includes it.
    pub fn assemble_blocked(&self) -> Option<String> {
        let graph = self.include_graph();
        let parent = graph.parent.get(self.active).copied().flatten()?;
        let root = self.root_of(self.active);
        Some(format!(
            "{} is included by {}: assemble {}",
            self.tab_name(self.active),
            self.tab_name(parent),
            self.tab_name(root)
        ))
    }

    /// Open tabs this tab includes, directly or not, with the path lwasm
    /// will look for (relative to the main file), for [`lwasm::Job::overlays`].
    pub(crate) fn overlays_for(&self, i: usize) -> Vec<(PathBuf, String, bool)> {
        if self.tabs.len() < 2 {
            return Vec::new();
        }
        let graph = self.include_graph();
        let mut seen = vec![false; graph.children.len()];
        seen[i] = true;
        let mut stack: Vec<(usize, PathBuf)> = graph.children[i]
            .iter()
            .map(|(j, name)| (*j, PathBuf::from(name)))
            .collect();
        let mut overlays = Vec::new();
        while let Some((j, relative)) = stack.pop() {
            if std::mem::replace(&mut seen[j], true) {
                continue;
            }
            let dir = relative.parent().map(Path::to_path_buf).unwrap_or_default();
            for (k, name) in &graph.children[j] {
                stack.push((*k, dir.join(name)));
            }
            overlays.push((relative, self.tab_source(j).to_owned(), self.tab_latin1(j)));
        }
        overlays
    }

    // ----- assemble as you type (one tab) -------------------------------------

    /// The tab marked "assemble as you type".
    pub fn watched_tab(&self) -> Option<usize> {
        (0..self.tabs.len()).find(|&i| self.tab_watched(i))
    }

    /// The tab that is actually assembled as you type: the marked one, or
    /// the file that includes it.
    pub fn watched_root(&self) -> Option<usize> {
        self.watched_tab().map(|i| self.root_of(i))
    }

    /// Results of the active tab follow the text as it is typed.
    pub fn active_is_live(&self) -> bool {
        self.watched_root() == Some(self.active)
    }

    /// Tick or untick "assemble as you type" for the active tab; on for one
    /// tab only.
    pub fn set_watched(&mut self, on: bool) {
        for doc in &mut self.tabs {
            doc.auto_assemble = false;
        }
        self.auto_assemble = on;
        self.auto_default = on;
        if on && self.stale {
            self.last_edit_time = None;
        }
    }

    /// An edit in an include tab makes the file that includes it stale.
    pub(crate) fn propagate_edit(&mut self, now: f64) {
        let root = self.root_of(self.active);
        if root != self.active {
            self.with_tab(root, |app| {
                app.invalidate();
                app.last_edit_time = Some(now);
            });
        }
    }

    // ----- other tabs' results ---------------------------------------------------

    /// (errors, warnings, assembled at least once, stale, summary) of tab `i`.
    pub fn tab_state(&self, i: usize) -> (usize, usize, bool, bool, String) {
        let (diagnostics, placed, entry, assembled, stale) = if i == self.active {
            (
                &self.diagnostics,
                &self.placed,
                self.entry_point,
                self.assembled_once,
                self.stale,
            )
        } else {
            let d = &self.tabs[i];
            (
                &d.diagnostics,
                &d.placed,
                d.entry_point,
                d.assembled_once,
                d.stale,
            )
        };
        let errors = diagnostics.iter().filter(|d| d.is_error()).count();
        (
            errors,
            diagnostics.len() - errors,
            assembled,
            stale,
            super::summary_of(placed, entry),
        )
    }

    /// Short state of tab `i` for the status bar.
    pub fn tab_state_text(&self, i: usize) -> String {
        let (errors, warnings, assembled, stale, summary) = self.tab_state(i);
        if !assembled {
            "not assembled".into()
        } else if errors > 0 {
            format!("{errors} error{}", plural(errors))
        } else if stale {
            "changed since last assembly".into()
        } else if warnings > 0 {
            format!("OK, {warnings} warning{} - {summary}", plural(warnings))
        } else {
            format!("OK - {summary}")
        }
    }

    // ----- settings ----------------------------------------------------------------

    pub(crate) fn tab_settings(&self, s: &mut Settings) {
        s.open_tabs = (0..self.tabs.len())
            .filter_map(|i| self.tab_path(i).map(Path::to_path_buf))
            .collect();
        s.active_tab = self.tab_path(self.active).map(Path::to_path_buf);
        s.watched_tab = self
            .watched_tab()
            .and_then(|i| self.tab_path(i).map(Path::to_path_buf));
    }

    /// Reopen the tabs of the last session. Returns false when none could
    /// be opened.
    pub fn restore_tabs(&mut self, s: &Settings) -> bool {
        let mut opened = false;
        for path in &s.open_tabs {
            if self.open_file(path).is_ok() {
                opened = true;
            }
        }
        if !opened {
            return false;
        }
        let watched = s
            .watched_tab
            .as_deref()
            .and_then(|p| self.tab_index_of_path(p));
        let active = s
            .active_tab
            .as_deref()
            .and_then(|p| self.tab_index_of_path(p));
        if let Some(w) = watched {
            self.switch_to(w);
            self.set_watched(true);
        }
        if let Some(a) = active {
            self.switch_to(a);
        }
        self.status = format!(
            "Reopened {} file{} from last time",
            self.tabs.len(),
            plural(self.tabs.len())
        );
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn include_names_from_source() {
        let src = "\tINCLUDE\tsub.asm\n\tinclude\t\"lib/deep.asm\"\tcomment\n\tUSE\tx.s\n\tINCLUDEBIN\tpic.bin\n* INCLUDE no\n";
        assert_eq!(include_names(src), ["sub.asm", "lib/deep.asm", "x.s"]);
    }

    #[test]
    fn normalized_paths_compare() {
        assert_eq!(
            normalized(Path::new(r"C:\Src\.\lib\..\Sub.ASM")),
            normalized(Path::new(r"c:\src\sub.asm"))
        );
    }

    #[test]
    fn tabs_swap_and_include_rules() {
        let dir = std::env::temp_dir().join(format!("lwed-tabs-{}", std::process::id()));
        let _ = std::fs::create_dir_all(dir.join("lib"));
        let main = dir.join("main.asm");
        let sub = dir.join("lib").join("sub.asm");
        std::fs::write(&main, "\tORG\t$100\n\tINCLUDE\tlib/sub.asm\n").unwrap();
        std::fs::write(&sub, "\tNOP\n").unwrap();
        let mut app = EditorApp::for_test();
        app.open_file(&main).unwrap();
        assert_eq!(app.tab_count(), 1, "the empty first tab is reused");
        // With files open, an Untitled tab is not replaced.
        app.new_tab();
        let other = dir.join("other.asm");
        std::fs::write(&other, "\tNOP\n").unwrap();
        app.open_file(&other).unwrap();
        assert_eq!(app.tab_count(), 3, "Untitled kept, other.asm in a new tab");
        assert_eq!(app.tab_name(1), "Untitled");
        app.close_tab_now(2);
        app.close_tab_now(1);
        app.switch_to(0);
        assert_eq!(
            (app.tab_count(), app.source_name().as_str()),
            (1, "main.asm")
        );
        app.set_watched(true);
        app.open_file(&sub).unwrap();
        assert_eq!(app.tab_count(), 2);
        assert_eq!(app.active_tab(), 1);
        assert!(
            app.assemble_blocked()
                .is_some_and(|w| w.contains("main.asm"))
        );
        assert!(
            !app.auto_assemble && app.tab_watched(0),
            "watch stays on main"
        );
        assert_eq!(app.watched_root(), Some(0));
        // Unsaved change in the include tab reaches lwasm.
        app.source.push_str("\tNOP\n");
        app.mark_edited(0.0);
        let overlays = app.overlays_for(0);
        assert_eq!(overlays.len(), 1);
        assert_eq!(overlays[0].0, PathBuf::from("lib/sub.asm"));
        app.switch_to(0);
        assert!(app.stale, "editing the include made main stale");
        app.assemble_now();
        assert_eq!(app.error_count(), 0, "{:?}", app.diagnostics);
        assert_eq!(app.placed.len(), 2, "both NOPs, one of them unsaved");
        assert!(app.tab_source(1).ends_with("\tNOP\n\tNOP\n"));
        assert!(app.tab_dirty(1) && !app.dirty);
        // The next session reopens both tabs, with the watch on main and
        // sub.asm in front.
        app.switch_to(1);
        let saved = app.settings();
        app.switch_to(0);
        assert_eq!(saved.open_tabs.len(), 2);
        let mut next = EditorApp::for_test();
        assert!(next.restore_tabs(&saved));
        assert_eq!(next.tab_count(), 2);
        assert_eq!(
            next.watched_tab().map(|i| next.tab_name(i)).as_deref(),
            Some("main.asm")
        );
        assert_eq!(next.source_name(), "sub.asm", "the active tab comes back");
        // Opening the same file again only switches to it.
        app.open_file(&sub).unwrap();
        assert_eq!((app.tab_count(), app.active_tab()), (2, 1));
        app.close_tab_now(1);
        assert_eq!(app.tab_count(), 1);
        assert_eq!(app.source_name(), "main.asm");
        assert!(app.stale, "closing the changed include re-runs main");
        app.assemble_now();
        assert_eq!(app.placed.len(), 1, "the unsaved NOP is gone with its tab");
        assert!(app.assemble_blocked().is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
