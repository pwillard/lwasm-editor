//! Drawing code. Every button calls an `EditorApp` method; native dialogs
//! live only in the small `*_dialog` wrappers here.

use std::path::PathBuf;

use eframe::egui::{
    self, Align, Color32, FontId, Key, KeyboardShortcut, Modifiers, RichText, ScrollArea,
    text::{CCursor, CCursorRange},
};
use rfd::FileDialog;

use super::highlight;
use super::{APP_NAME, EditorApp, Pending, ResultTab, SOURCE_EXTENSIONS, plural};
use crate::listing::ByteRole;
use crate::lwasm::{Cpu, Format, Severity};
use crate::reference::{Avail, LineHelp};

const NEW: KeyboardShortcut = KeyboardShortcut::new(Modifiers::COMMAND, Key::N);
const OPEN: KeyboardShortcut = KeyboardShortcut::new(Modifiers::COMMAND, Key::O);
const SAVE: KeyboardShortcut = KeyboardShortcut::new(Modifiers::COMMAND, Key::S);
const SAVE_AS: KeyboardShortcut =
    KeyboardShortcut::new(Modifiers::COMMAND.plus(Modifiers::SHIFT), Key::S);
const EXPORT: KeyboardShortcut = KeyboardShortcut::new(Modifiers::COMMAND, Key::E);
const FIND: KeyboardShortcut = KeyboardShortcut::new(Modifiers::COMMAND, Key::F);
const GOTO: KeyboardShortcut = KeyboardShortcut::new(Modifiers::COMMAND, Key::G);
const ASSEMBLE: KeyboardShortcut = KeyboardShortcut::new(Modifiers::NONE, Key::F7);
const FIND_NEXT: KeyboardShortcut = KeyboardShortcut::new(Modifiers::NONE, Key::F3);
const NEXT_PROBLEM: KeyboardShortcut = KeyboardShortcut::new(Modifiers::NONE, Key::F8);
const ZOOM_IN: KeyboardShortcut = KeyboardShortcut::new(Modifiers::COMMAND, Key::Equals);
const ZOOM_OUT: KeyboardShortcut = KeyboardShortcut::new(Modifiers::COMMAND, Key::Minus);
const ZOOM_RESET: KeyboardShortcut = KeyboardShortcut::new(Modifiers::COMMAND, Key::Num0);
const CLOSE_TAB: KeyboardShortcut = KeyboardShortcut::new(Modifiers::COMMAND, Key::W);
const NEXT_TAB: KeyboardShortcut = KeyboardShortcut::new(Modifiers::COMMAND, Key::Tab);
const PREV_TAB: KeyboardShortcut =
    KeyboardShortcut::new(Modifiers::COMMAND.plus(Modifiers::SHIFT), Key::Tab);

pub const KEYS_HELP: &[(&str, &str)] = &[
    ("F7", "Assemble now"),
    ("F8", "Go to the next problem"),
    ("Ctrl+E", "Export (write the output file with lwasm)"),
    (
        "Ctrl+N / Ctrl+O",
        "New program / Open (each in its own tab)",
    ),
    ("Ctrl+Tab / Ctrl+Shift+Tab", "Next / previous tab"),
    ("Ctrl+W", "Close the tab (middle-click a tab does the same)"),
    ("Ctrl+S / Ctrl+Shift+S", "Save / Save as"),
    ("Ctrl+F, F3", "Find, find next"),
    ("Ctrl+G", "Go to line"),
    (
        "Ctrl+ + / Ctrl+ - / Ctrl+0",
        "Editor text larger / smaller / reset",
    ),
    (
        "Tab",
        "Insert a tab (stops every 8 columns, like lwasm listings)",
    ),
    (
        "Enter",
        "New line starts at the instruction column (View menu)",
    ),
    ("Shift+Enter", "New line starts in column 1, for a label"),
];

/// Common pragmas offered as check boxes in Options.
const QUICK_PRAGMAS: &[&str] = &[
    "autobranchlength",
    "operandsizewarning",
    "cescapes",
    "6809conv",
    "6309conv",
    "symbolnocase",
    "condundefzero",
    "noforwardrefmax",
    "undefextern",
    "export",
    "dollarnotlocal",
    "pcaspcr",
    "m80ext",
    "qrts",
    "asm09",
];

fn ok_color(dark: bool) -> Color32 {
    if dark {
        Color32::from_rgb(110, 200, 120)
    } else {
        Color32::from_rgb(20, 120, 40)
    }
}

fn error_color(dark: bool) -> Color32 {
    if dark {
        Color32::from_rgb(255, 110, 110)
    } else {
        Color32::from_rgb(190, 20, 20)
    }
}

fn warn_color(dark: bool) -> Color32 {
    if dark {
        Color32::from_rgb(230, 190, 90)
    } else {
        Color32::from_rgb(150, 100, 0)
    }
}

fn address_color(dark: bool) -> Color32 {
    if dark {
        Color32::from_rgb(140, 170, 200)
    } else {
        Color32::from_rgb(60, 90, 130)
    }
}

fn cycles_color(dark: bool) -> Color32 {
    if dark {
        Color32::from_rgb(200, 160, 220)
    } else {
        Color32::from_rgb(120, 60, 140)
    }
}

/// Band and edge marker on the line reached by a jump; `flash` (1..0)
/// makes the band brighter for the first moments.
fn jump_mark_colors(dark: bool, flash: f32) -> (Color32, Color32) {
    let (calm, bright, edge) = if dark {
        (
            [70, 62, 28],
            [140, 120, 40],
            Color32::from_rgb(240, 200, 80),
        )
    } else {
        (
            [255, 243, 190],
            [255, 220, 110],
            Color32::from_rgb(220, 150, 0),
        )
    };
    let mix = |a: u8, b: u8| (a as f32 + (b as f32 - a as f32) * flash).round() as u8;
    (
        Color32::from_rgb(
            mix(calm[0], bright[0]),
            mix(calm[1], bright[1]),
            mix(calm[2], bright[2]),
        ),
        edge,
    )
}

const JUMP_FLASH_SECONDS: f64 = 1.2;

fn current_line_color(dark: bool) -> Color32 {
    if dark {
        Color32::from_rgb(38, 42, 52)
    } else {
        Color32::from_rgb(232, 238, 248)
    }
}

impl EditorApp {
    // ----- dialog wrappers -----------------------------------------------

    fn source_dir(&self) -> Option<PathBuf> {
        self.source_path
            .as_deref()
            .and_then(|p| p.parent())
            .map(|p| p.to_path_buf())
    }

    fn open_dialog(&mut self) {
        if self.unattended {
            return;
        }
        let mut dialog = FileDialog::new()
            .set_title("Open 6809 source")
            .add_filter("Assembler source", SOURCE_EXTENSIONS)
            .add_filter("All files", &["*"]);
        if let Some(dir) = self.source_dir() {
            dialog = dialog.set_directory(dir);
        }
        if let Some(paths) = dialog.pick_files() {
            for path in paths {
                let result = self.open_file(&path);
                self.show_error(result);
            }
        }
    }

    /// Returns false when the user cancelled.
    fn save(&mut self) -> bool {
        match self.source_path.clone() {
            Some(path) => {
                let result = self.save_source_to(&path);
                let ok = result.is_ok();
                self.show_error(result);
                ok
            }
            None => self.save_as_dialog(),
        }
    }

    fn save_as_dialog(&mut self) -> bool {
        if self.unattended {
            return false;
        }
        let name = match &self.source_path {
            Some(_) => self.source_name(),
            None => "program.asm".to_owned(),
        };
        let mut dialog = FileDialog::new()
            .set_title("Save source as")
            .add_filter("Assembler source", SOURCE_EXTENSIONS)
            .set_file_name(name);
        if let Some(dir) = self.source_dir() {
            dialog = dialog.set_directory(dir);
        }
        match dialog.save_file() {
            Some(path) => {
                let result = self.save_source_to(&path);
                let ok = result.is_ok();
                self.show_error(result);
                ok
            }
            None => false,
        }
    }

    fn export_dialog(&mut self) {
        if let Some(why) = self.assemble_blocked() {
            self.status = why;
            return;
        }
        if self.stale || !self.assembled_once {
            self.assemble_and_show();
        }
        if self.error_count() > 0 {
            self.tab = ResultTab::Problems;
            self.status = format!(
                "Cannot export: {} error{} - fix them first (see Problems)",
                self.error_count(),
                plural(self.error_count())
            );
            return;
        }
        if self.unattended {
            return;
        }
        let extension = self.format.extension();
        let default = self.default_output_path();
        let name = default
            .as_deref()
            .and_then(|p| p.file_name())
            .and_then(|n| n.to_str())
            .map(str::to_owned)
            .unwrap_or_else(|| format!("program.{extension}"));
        let mut dialog = FileDialog::new()
            .set_title(format!("Export {}", self.format.label()))
            .add_filter(self.format.label(), &[extension])
            .add_filter("All files", &["*"])
            .set_file_name(name);
        if let Some(dir) = default
            .as_deref()
            .and_then(|p| p.parent())
            .filter(|p| p.is_dir())
            .map(|p| p.to_path_buf())
            .or_else(|| self.source_dir())
        {
            dialog = dialog.set_directory(dir);
        }
        if let Some(path) = dialog.save_file() {
            let result = self.export_to(&path);
            self.show_error(result);
        }
    }

    fn browse_lwasm(&mut self) {
        if self.unattended {
            return;
        }
        if let Some(path) = FileDialog::new()
            .set_title("Where is lwasm.exe?")
            .add_filter("lwasm", &["exe"])
            .pick_file()
        {
            self.lwasm_path = path.display().to_string();
            self.locate_lwasm();
            self.invalidate();
        }
    }

    fn add_include_dir_dialog(&mut self) {
        if self.unattended {
            return;
        }
        let mut dialog = FileDialog::new().set_title("Add an include folder");
        if let Some(dir) = self.source_dir() {
            dialog = dialog.set_directory(dir);
        }
        if let Some(dir) = dialog.pick_folder() {
            if !self.include_dirs_text.trim().is_empty() {
                self.include_dirs_text.push('\n');
            }
            self.include_dirs_text.push_str(&dir.display().to_string());
            self.invalidate();
        }
    }

    fn run(&mut self, ctx: &egui::Context, action: Pending) {
        match action {
            Pending::New => self.new_tab(),
            Pending::Open(Some(path)) => {
                let result = self.open_file(&path);
                self.show_error(result);
            }
            Pending::Open(None) => self.open_dialog(),
            Pending::Close(id) => {
                if let Some(i) = self.tab_index_of_id(id) {
                    self.close_tab_now(i);
                }
            }
            Pending::Quit => {
                // One question per changed tab.
                if let Some(i) = self.first_dirty_tab()
                    && !self.unattended
                {
                    self.switch_to(i);
                    self.pending = Some(Pending::Quit);
                    return;
                }
                self.quit_confirmed = true;
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
        }
    }

    fn request_and_run(&mut self, ctx: &egui::Context, action: Pending) {
        if let Some(action) = self.request(action) {
            self.run(ctx, action);
        }
    }

    fn apply_theme(&self, ctx: &egui::Context) {
        let preference = match self.theme.as_str() {
            "dark" => egui::ThemePreference::Dark,
            "light" => egui::ThemePreference::Light,
            _ => egui::ThemePreference::System,
        };
        if ctx.options(|o| o.theme_preference) != preference {
            ctx.set_theme(preference);
        }
    }

    /// Jumps to the next line with a problem after the cursor (wraps).
    pub fn next_problem(&mut self) -> bool {
        let mut lines: Vec<usize> = self
            .diagnostics
            .iter()
            .filter_map(|d| d.editor_line)
            .collect();
        lines.sort_unstable();
        lines.dedup();
        let next = lines
            .iter()
            .copied()
            .find(|l| *l > self.cursor.0)
            .or_else(|| lines.first().copied());
        match next {
            Some(line) => self.jump_to_line(line),
            None => false,
        }
    }

    // ----- shortcuts --------------------------------------------------------

    fn handle_shortcuts(&mut self, ctx: &egui::Context) {
        if self.pending.is_some() {
            return;
        }
        let pressed = |s: &KeyboardShortcut| ctx.input_mut(|i| i.consume_shortcut(s));
        // Order matters: Ctrl+Shift+S before Ctrl+S.
        if pressed(&SAVE_AS) {
            self.save_as_dialog();
        }
        if pressed(&SAVE) {
            self.save();
        }
        // Ctrl+Shift+Tab before Ctrl+Tab.
        if pressed(&PREV_TAB) {
            self.next_tab(-1);
        }
        if pressed(&NEXT_TAB) {
            self.next_tab(1);
        }
        if pressed(&CLOSE_TAB) {
            let id = self.doc_id;
            self.request_and_run(ctx, Pending::Close(id));
        }
        if pressed(&NEW) {
            self.request_and_run(ctx, Pending::New);
        }
        if pressed(&OPEN) {
            self.request_and_run(ctx, Pending::Open(None));
        }
        if pressed(&EXPORT) {
            self.export_dialog();
        }
        if pressed(&ASSEMBLE) {
            self.assemble_and_show();
        }
        if pressed(&NEXT_PROBLEM) {
            self.next_problem();
        }
        if pressed(&FIND) {
            self.find.open = true;
            self.find.focus = true;
        }
        if pressed(&FIND_NEXT) {
            self.find_from_cursor(ctx);
        }
        if pressed(&GOTO) {
            self.goto_open = true;
            self.goto_text.clear();
        }
        if pressed(&ZOOM_IN) {
            self.font_size = (self.font_size + 1.0).min(32.0);
        }
        if pressed(&ZOOM_OUT) {
            self.font_size = (self.font_size - 1.0).max(8.0);
        }
        if pressed(&ZOOM_RESET) {
            self.font_size = 14.0;
        }
    }

    fn find_from_cursor(&mut self, ctx: &egui::Context) {
        let from = egui::TextEdit::load_state(ctx, self.editor_id())
            .and_then(|s| s.cursor.char_range())
            .map(|r| r.primary.index.0.max(r.secondary.index.0))
            .unwrap_or(0);
        match self.find_next(&self.find.query.clone(), from) {
            Some(range) => {
                self.find.not_found = false;
                self.select_request = Some(range);
                let (line, _) = self.line_col(range.0);
                self.status = format!("Found \"{}\" on line {line}", self.find.query);
            }
            None => {
                self.find.not_found = !self.find.query.is_empty();
            }
        }
    }

    // ----- menu bar ---------------------------------------------------------

    fn menu_bar(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        egui::MenuBar::new().ui(ui, |ui| {
            ui.menu_button("File", |ui| {
                if ui
                    .add(egui::Button::new("New").shortcut_text("Ctrl+N"))
                    .clicked()
                {
                    self.request_and_run(&ctx, Pending::New);
                }
                if ui
                    .add(egui::Button::new("Open...").shortcut_text("Ctrl+O"))
                    .clicked()
                {
                    self.request_and_run(&ctx, Pending::Open(None));
                }
                ui.add_enabled_ui(!self.recent.is_empty(), |ui| {
                    ui.menu_button("Open recent", |ui| {
                        for path in self.recent.clone() {
                            if ui.button(path.display().to_string()).clicked() {
                                self.request_and_run(&ctx, Pending::Open(Some(path)));
                            }
                        }
                        ui.separator();
                        if ui.button("Clear list").clicked() {
                            self.recent.clear();
                        }
                    });
                });
                ui.separator();
                if ui
                    .add(egui::Button::new("Save").shortcut_text("Ctrl+S"))
                    .clicked()
                {
                    self.save();
                }
                if ui
                    .add(egui::Button::new("Save as...").shortcut_text("Ctrl+Shift+S"))
                    .clicked()
                {
                    self.save_as_dialog();
                }
                ui.separator();
                if ui
                    .add(egui::Button::new("Export...").shortcut_text("Ctrl+E"))
                    .clicked()
                {
                    self.export_dialog();
                }
                ui.separator();
                if ui.button("Exit").clicked() {
                    ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                }
            });
            ui.menu_button("Edit", |ui| {
                if ui
                    .add(egui::Button::new("Find...").shortcut_text("Ctrl+F"))
                    .clicked()
                {
                    self.find.open = true;
                    self.find.focus = true;
                }
                if ui
                    .add(egui::Button::new("Find next").shortcut_text("F3"))
                    .clicked()
                {
                    self.find_from_cursor(&ctx);
                }
                if ui
                    .add(egui::Button::new("Go to line...").shortcut_text("Ctrl+G"))
                    .clicked()
                {
                    self.goto_open = true;
                    self.goto_text.clear();
                }
                if ui
                    .add(egui::Button::new("Next problem").shortcut_text("F8"))
                    .clicked()
                {
                    self.next_problem();
                }
            });
            ui.menu_button("Build", |ui| {
                if ui
                    .add(egui::Button::new("Assemble").shortcut_text("F7"))
                    .clicked()
                {
                    self.assemble_and_show();
                }
                if ui
                    .add(egui::Button::new("Export...").shortcut_text("Ctrl+E"))
                    .clicked()
                {
                    self.export_dialog();
                }
                ui.separator();
                self.watch_checkbox(ui, "Assemble as you type (this tab)");
                ui.menu_button("CPU", |ui| {
                    for cpu in [Cpu::M6809, Cpu::H6309] {
                        if ui.radio(self.cpu == cpu, cpu.name()).clicked() {
                            self.cpu = cpu;
                            self.invalidate();
                        }
                    }
                });
                if ui
                    .checkbox(&mut self.compat_6800, "6800 compatibility (6800compat)")
                    .changed()
                {
                    self.invalidate();
                }
                ui.menu_button("Output format", |ui| {
                    for format in Format::ALL {
                        if ui.radio(self.format == format, format.label()).clicked() {
                            self.set_format(format);
                        }
                    }
                });
                ui.separator();
                if ui.button("lwasm options...").clicked() {
                    self.show_options = true;
                }
            });
            ui.menu_button("View", |ui| {
                ui.checkbox(
                    &mut self.show_addresses,
                    "Addresses and bytes beside the source",
                );
                ui.checkbox(&mut self.show_cycles, "Clock cycles beside the source");
                ui.checkbox(&mut self.highlight_line, "Highlight the current line");
                ui.checkbox(&mut self.field_guides, "Field guides (shaded label column)");
                ui.checkbox(&mut self.show_help, "Instruction help under the editor");
                ui.checkbox(
                    &mut self.auto_indent,
                    "New lines start at the instruction column",
                );
                ui.separator();
                if ui
                    .add(egui::Button::new("Larger text").shortcut_text("Ctrl++"))
                    .clicked()
                {
                    self.font_size = (self.font_size + 1.0).min(32.0);
                }
                if ui
                    .add(egui::Button::new("Smaller text").shortcut_text("Ctrl+-"))
                    .clicked()
                {
                    self.font_size = (self.font_size - 1.0).max(8.0);
                }
                if ui
                    .add(egui::Button::new("Reset text size").shortcut_text("Ctrl+0"))
                    .clicked()
                {
                    self.font_size = 14.0;
                }
                ui.separator();
                ui.label("Theme");
                for (key, label) in [
                    ("system", "Follow Windows"),
                    ("dark", "Dark"),
                    ("light", "Light"),
                ] {
                    if ui.radio(self.theme == key, label).clicked() {
                        self.theme = key.into();
                    }
                }
            });
            ui.menu_button("Help", |ui| {
                if ui.button("Keys and tips").clicked() {
                    self.show_keys = true;
                }
                if ui.button(format!("About {APP_NAME}")).clicked() {
                    self.show_about = true;
                }
            });
        });
    }

    /// "Assemble as you type" for the active tab: on for one tab only.
    fn watch_checkbox(&mut self, ui: &mut egui::Ui, label: &str) {
        let blocked = self.assemble_blocked();
        let mut on = self.auto_assemble;
        let response = ui.add_enabled(blocked.is_none(), egui::Checkbox::new(&mut on, label));
        let response = match &blocked {
            Some(why) => response.on_disabled_hover_text(format!(
                "{why}. Edits here re-run it when that file is assembled as you type."
            )),
            None => response.on_hover_text(
                "Run lwasm on this tab shortly after you stop typing. Only one tab at a \
                 time; ticking it here takes it off the other tab.",
            ),
        };
        if response.changed() {
            self.set_watched(on);
        }
    }

    /// One button per open file, above the editor.
    fn tab_strip(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        let dark = ui.visuals().dark_mode;
        let live = self.watched_root();
        let mut switch = None;
        let mut close = None;
        let mut new = false;
        self.tab_rects.clear();
        ScrollArea::horizontal()
            .id_salt("file-tabs")
            .auto_shrink([false, true])
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 2.0;
                    for i in 0..self.tab_count() {
                        let name = self.tab_name(i);
                        let parent = self.tab_included_by(i);
                        let mut text = RichText::new(format!(
                            "{name}{}",
                            if self.tab_dirty(i) { " *" } else { "" }
                        ));
                        if parent.is_some() {
                            text = text.italics();
                        }
                        let is_live = live == Some(i);
                        if is_live {
                            let (rect, _) = ui
                                .allocate_exact_size(egui::vec2(10.0, 10.0), egui::Sense::hover());
                            ui.painter()
                                .circle_filled(rect.center(), 4.0, ok_color(dark));
                        }
                        let mut hover = self.tab_path(i).map_or_else(
                            || "Not saved yet".to_owned(),
                            |p| p.display().to_string(),
                        );
                        if let Some(p) = parent {
                            hover.push_str(&format!(
                                "\nIncluded by {}: assembled as part of {}",
                                self.tab_name(p),
                                self.tab_name(self.root_of(i))
                            ));
                        }
                        if is_live {
                            hover.push_str("\nAssembled as you type (green dot)");
                        }
                        hover.push_str("\nMiddle-click or Ctrl+W to close");
                        let response = ui
                            .add(egui::Button::selectable(i == self.active_tab(), text))
                            .on_hover_text(hover);
                        self.tab_rects.push(response.rect);
                        if response.clicked() {
                            switch = Some(i);
                        }
                        if response.middle_clicked() {
                            close = Some(i);
                        }
                        if ui
                            .add(egui::Button::new(RichText::new("x").small()).frame(false))
                            .on_hover_text(format!("Close {name}"))
                            .clicked()
                        {
                            close = Some(i);
                        }
                        ui.add_space(8.0);
                    }
                    if ui
                        .add(egui::Button::new("+").frame(false))
                        .on_hover_text("New tab (Ctrl+N)")
                        .clicked()
                    {
                        new = true;
                    }
                });
            });
        ui.separator();
        if let Some(i) = switch {
            self.switch_to(i);
        }
        if let Some(i) = close {
            let id = self.tab_id(i);
            self.request_and_run(&ctx, Pending::Close(id));
        }
        if new {
            self.new_tab();
        }
    }

    // ----- toolbar ----------------------------------------------------------

    fn toolbar(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        let dark = ui.visuals().dark_mode;
        ui.horizontal_wrapped(|ui| {
            if ui
                .button("New")
                .on_hover_text("New program (Ctrl+N)")
                .clicked()
            {
                self.request_and_run(&ctx, Pending::New);
            }
            if ui
                .button("Open...")
                .on_hover_text("Open a source file (Ctrl+O)")
                .clicked()
            {
                self.request_and_run(&ctx, Pending::Open(None));
            }
            let save_label = if self.dirty { "Save *" } else { "Save" };
            if ui
                .button(save_label)
                .on_hover_text("Save the source (Ctrl+S)")
                .clicked()
            {
                self.save();
            }
            ui.separator();

            ui.label("CPU");
            let before = self.cpu;
            egui::ComboBox::from_id_salt("cpu")
                .selected_text(self.cpu.name())
                .width(64.0)
                .show_ui(ui, |ui| {
                    ui.selectable_value(&mut self.cpu, Cpu::M6809, "6809")
                        .on_hover_text("lwasm --6809: 6309 instructions are errors");
                    ui.selectable_value(&mut self.cpu, Cpu::H6309, "6309")
                        .on_hover_text("lwasm --6309: 6809 and 6309 instructions");
                })
                .response
                .on_hover_text(
                    "Processor for lwasm (-9 or -3). A PRAGMA 6809 or PRAGMA 6309 line in \
                     the source changes it from that line on.",
                );
            if self.cpu != before {
                self.invalidate();
            }
            self.source_cpu_note(ui);
            if ui
                .checkbox(&mut self.compat_6800, "6800 compat")
                .on_hover_text(
                    "lwasm --6800compat: accept 6800 instructions such as INX, TAB, CBA, \
                     CLC, assembled as 6809 code",
                )
                .changed()
            {
                self.invalidate();
            }
            let assemble = egui::Button::new(RichText::new("Assemble").strong()).fill(if dark {
                Color32::from_rgb(40, 80, 140)
            } else {
                Color32::from_rgb(190, 215, 245)
            });
            let blocked = self.assemble_blocked();
            let response = ui.add_enabled(blocked.is_none(), assemble);
            let response = match &blocked {
                Some(why) => response.on_disabled_hover_text(why.as_str()),
                None => response.on_hover_text("Run lwasm now (F7)"),
            };
            if response.clicked() {
                self.assemble_and_show();
            }
            self.watch_checkbox(ui, "as you type");
            ui.separator();

            ui.label("Output");
            let mut format = self.format;
            egui::ComboBox::from_id_salt("format")
                .selected_text(format.label())
                .width(220.0)
                .show_ui(ui, |ui| {
                    for f in Format::ALL {
                        ui.selectable_value(&mut format, f, f.label());
                    }
                });
            if format != self.format {
                self.set_format(format);
            }
            let response = ui.add_enabled(blocked.is_none(), egui::Button::new("Export..."));
            let response = match &blocked {
                Some(why) => response.on_disabled_hover_text(why.as_str()),
                None => response.on_hover_text("Write the output file with lwasm (Ctrl+E)"),
            };
            if response.clicked() {
                self.export_dialog();
            }
            if ui
                .button("Options...")
                .on_hover_text("lwasm location, pragmas, defines, include folders")
                .clicked()
            {
                self.show_options = true;
            }
        });
    }

    /// Beside the CPU box: a PRAGMA line in the source that sets the CPU.
    fn source_cpu_note(&mut self, ui: &mut egui::Ui) {
        let Some((line, cpu)) = self.source_cpu_line() else {
            return;
        };
        let dark = ui.visuals().dark_mode;
        let text = format!("line {line}: PRAGMA {}", cpu.name());
        let rich = if cpu == self.cpu {
            RichText::new(text).weak()
        } else {
            RichText::new(text).color(warn_color(dark))
        };
        if ui
            .link(rich)
            .on_hover_text(
                "The source switches the CPU itself from this line on. Click to see the line.",
            )
            .clicked()
        {
            self.jump_to_line(line);
        }
    }

    // ----- status bar -------------------------------------------------------

    fn status_bar(&mut self, ui: &mut egui::Ui) {
        let dark = ui.visuals().dark_mode;
        ui.horizontal(|ui| {
            let running = self.job.is_some();
            let root = self.root_of(self.active_tab());
            let (color, text) = if self.lwasm_exe.is_none() {
                (
                    error_color(dark),
                    "lwasm.exe not found - Build > lwasm options".to_owned(),
                )
            } else if root != self.active_tab() {
                // An include tab: the state of the file that includes it.
                let (errors, _, assembled, stale, _) = self.tab_state(root);
                let color = if !assembled {
                    ui.visuals().weak_text_color()
                } else if errors > 0 {
                    error_color(dark)
                } else if stale {
                    warn_color(dark)
                } else {
                    ok_color(dark)
                };
                (
                    color,
                    format!("{}: {}", self.tab_name(root), self.tab_state_text(root)),
                )
            } else if !self.assembled_once {
                (ui.visuals().weak_text_color(), "Not assembled".to_owned())
            } else if self.error_count() > 0 {
                let n = self.error_count();
                (error_color(dark), format!("{n} error{}", plural(n)))
            } else if self.stale || running {
                (warn_color(dark), "Changed since last assembly".to_owned())
            } else if self.warning_count() > 0 {
                let n = self.warning_count();
                (
                    warn_color(dark),
                    format!("OK, {n} warning{} - {}", plural(n), self.summary()),
                )
            } else {
                (ok_color(dark), format!("OK - {}", self.summary()))
            };
            let (rect, _) = ui.allocate_exact_size(egui::vec2(12.0, 12.0), egui::Sense::hover());
            ui.painter().circle_filled(rect.center(), 5.0, color);
            let response = ui.add(
                egui::Label::new(RichText::new(text).color(color)).sense(egui::Sense::click()),
            );
            if response.clicked() {
                if self.lwasm_exe.is_none() {
                    self.show_options = true;
                } else if root != self.active_tab() {
                    self.switch_to(root);
                    self.tab = ResultTab::Problems;
                } else if !self.diagnostics.is_empty() {
                    self.tab = ResultTab::Problems;
                }
            }
            if !self.status.starts_with("Assembly ") {
                ui.separator();
                let room = (ui.available_width() - 300.0).max(80.0);
                let height = ui.spacing().interact_size.y;
                ui.allocate_ui_with_layout(
                    egui::vec2(room, height),
                    egui::Layout::left_to_right(Align::Center),
                    |ui| {
                        ui.add(egui::Label::new(&self.status).truncate())
                            .on_hover_text(&self.status);
                    },
                );
            }
            ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                let (cpu, from_line) = self.cpu_at_cursor();
                let cpu_label = ui.label(format!("CPU {}", cpu.name()));
                if let Some(line) = from_line {
                    cpu_label.on_hover_text(format!("Set by PRAGMA on line {line}"));
                }
                ui.separator();
                ui.label(format!("Ln {}, Col {}", self.cursor.0, self.cursor.1));
                if !self.lwasm_version.is_empty() {
                    ui.separator();
                    ui.label(RichText::new(&self.lwasm_version).weak());
                }
            });
        });
    }

    // ----- editor -----------------------------------------------------------

    fn editor(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        let dark = ui.visuals().dark_mode;
        let font = FontId::monospace(self.font_size);
        let id = self.editor_id();

        self.tab_strip(ui);

        if self.find.open {
            ui.horizontal(|ui| {
                ui.label("Find");
                let response = ui.add(
                    egui::TextEdit::singleline(&mut self.find.query)
                        .desired_width(220.0)
                        .hint_text("text to find"),
                );
                if self.find.focus {
                    response.request_focus();
                    self.find.focus = false;
                }
                if response.changed() {
                    self.find.not_found = false;
                }
                let enter = response.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
                if ui
                    .button("Next")
                    .on_hover_text("Find next (Enter, F3)")
                    .clicked()
                    || enter
                {
                    self.find_from_cursor(&ctx);
                    if enter {
                        response.request_focus();
                    }
                }
                if self.find.not_found {
                    ui.label(RichText::new("not found").color(error_color(dark)));
                }
                if ui.button("Close").clicked() || ui.input(|i| i.key_pressed(Key::Escape)) {
                    self.find.open = false;
                }
            });
            ui.separator();
        }

        let mut scroll_to: Option<usize> = None;
        if let Some((start, end)) = self.select_request.take() {
            let mut state = egui::TextEdit::load_state(&ctx, id).unwrap_or_default();
            state.cursor.set_char_range(Some(CCursorRange::two(
                CCursor::new(start),
                CCursor::new(end),
            )));
            state.store(&ctx, id);
            ctx.memory_mut(|m| m.request_focus(id));
            scroll_to = Some(end);
        } else if self.refocus_frames > 0 {
            self.refocus_frames -= 1;
            ctx.memory_mut(|m| m.request_focus(id));
        }
        let now = ctx.input(|i| i.time);
        let mut jump_mark: Option<(usize, f32, usize)> = None;
        if let Some((line, started)) = self.jump_mark {
            let started = started.unwrap_or(now);
            self.jump_mark = Some((line, Some(started)));
            let flash = (1.0 - (now - started) / JUMP_FLASH_SECONDS).clamp(0.0, 1.0) as f32;
            if flash > 0.0 {
                ctx.request_repaint();
            }
            match self.line_char_range(line) {
                Some((start, _)) => jump_mark = Some((line, flash, start)),
                None => self.jump_mark = None,
            }
        }

        let row_height = ctx.fonts_mut(|f| f.row_height(&font));
        let line_count = self.source.split('\n').count().max(1);
        let digits = line_count.to_string().len().max(3);

        // Gutter: line numbers, address + bytes, cycles; red/amber where
        // lwasm reported problems.
        let mut gutter = egui::text::LayoutJob::default();
        let weak = ui.visuals().weak_text_color();
        let show_results =
            !(self.stale && !self.active_is_live()) && self.assemble_blocked().is_none();
        for line in 1..=line_count {
            let has_error = self.error_lines.binary_search(&line).is_ok();
            let has_warning = self.warning_lines.binary_search(&line).is_ok();
            let marked = jump_mark.is_some_and(|(l, _, _)| l == line);
            let current = (self.highlight_line && line == self.cursor.0) || marked;
            let number_color = if has_error {
                error_color(dark)
            } else if has_warning {
                warn_color(dark)
            } else if current {
                ui.visuals().strong_text_color()
            } else {
                weak
            };
            gutter.append(
                &format!("{line:>digits$} "),
                0.0,
                egui::TextFormat::simple(font.clone(), number_color),
            );
            if self.show_addresses {
                let text = if show_results {
                    self.gutter_bytes(line)
                } else {
                    String::new()
                };
                gutter.append(
                    &format!("{text:<14}"),
                    0.0,
                    egui::TextFormat::simple(font.clone(), address_color(dark)),
                );
            }
            if self.show_cycles {
                let text = if show_results {
                    self.gutter_cycles(line)
                } else {
                    String::new()
                };
                gutter.append(
                    &format!("{text:>5} "),
                    0.0,
                    egui::TextFormat::simple(font.clone(), cycles_color(dark)),
                );
            }
            if line < line_count {
                gutter.append("\n", 0.0, egui::TextFormat::simple(font.clone(), weak));
            }
        }

        let error_lines = self.error_lines.clone();
        let warning_lines = self.warning_lines.clone();
        let marks: Vec<(usize, std::ops::Range<usize>)> =
            self.hints().iter().map(|h| (h.0, h.1.clone())).collect();
        let layout_font = font.clone();
        let tabs = ctx.fonts_mut(|f| highlight::TabWidths {
            space: f.glyph_width(&font, ' '),
            tab_glyph: f.glyph_width(&font, '\t'),
        });
        let mut layouter = move |ui: &egui::Ui, buf: &dyn egui::TextBuffer, _wrap: f32| {
            let job = highlight::layout_job(
                buf.as_str(),
                layout_font.clone(),
                dark,
                &error_lines,
                &warning_lines,
                &marks,
                Some(tabs),
            );
            ui.ctx().fonts_mut(|f| f.layout_job(job))
        };
        let enter_pressed = ctx.memory(|m| m.has_focus(id))
            && ctx.input(|i| i.key_pressed(Key::Enter) && i.modifiers.is_none());
        // Shift+Enter: a new line in column 1 (a label line), no indent.
        if ctx.memory(|m| m.has_focus(id))
            && ctx.input_mut(|i| i.consume_key(Modifiers::SHIFT, Key::Enter))
            && let Some(range) =
                egui::TextEdit::load_state(&ctx, id).and_then(|s| s.cursor.char_range())
        {
            let [a, b] = [range.primary.index.0, range.secondary.index.0];
            let at = self.break_to_label_line(a.min(b), a.max(b));
            self.select_request = Some((at, at));
            self.jump_mark = None;
            self.mark_edited(now);
        }
        let guide_space = tabs.space;

        let editor_bg = ui.visuals().extreme_bg_color;
        egui::Frame::new()
            .fill(editor_bg)
            .stroke(ui.visuals().widgets.noninteractive.bg_stroke)
            .show(ui, |ui| {
                ScrollArea::both()
                    .id_salt(("editor-scroll", self.doc_id))
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        let guide_shape = ui.painter().add(egui::Shape::Noop);
                        let highlight_shape = ui.painter().add(egui::Shape::Noop);
                        let mark_shape = ui.painter().add(egui::Shape::Noop);
                        let row_left = ui.max_rect().left();
                        let row_right = ui.clip_rect().right().max(ui.max_rect().right());
                        ui.horizontal_top(|ui| {
                            let gutter_response = ui.add(
                                egui::Label::new(gutter)
                                    .selectable(false)
                                    .extend()
                                    .sense(egui::Sense::hover()),
                            );
                            self.gutter_rows = Some((gutter_response.rect, row_height));
                            // Hover text for the row under the pointer.
                            if let Some(pos) = gutter_response.hover_pos() {
                                let row = ((pos.y - gutter_response.rect.top()) / row_height)
                                    as usize
                                    + 1;
                                // At the pointer: the gutter is one tall widget,
                                // and a normal tooltip goes below all of it.
                                if let Some(tip) = self.gutter_tooltip(row) {
                                    gutter_response.on_hover_text_at_pointer(tip);
                                }
                            }
                            let rows =
                                ((ui.available_height() / row_height) as usize).max(line_count);
                            let output = egui::TextEdit::multiline(&mut self.source)
                                .id(id)
                                .font(font.clone())
                                .code_editor()
                                .lock_focus(true)
                                .frame(egui::Frame::NONE)
                                .desired_width(f32::INFINITY)
                                .desired_rows(rows)
                                .layouter(&mut layouter)
                                .show(ui);
                            if self.field_guides {
                                // Label column: from the text's left edge to the
                                // first tab stop, where instructions start.
                                let left = output.galley_pos.x;
                                let stop = left + highlight::TAB_STOP as f32 * guide_space;
                                let top = output.response.rect.top();
                                let bottom =
                                    output.response.rect.bottom().max(ui.clip_rect().bottom());
                                let rect = egui::Rect::from_x_y_ranges(
                                    left - 2.0..=stop - 3.0,
                                    top..=bottom,
                                );
                                let (fill, edge) = if dark {
                                    (
                                        egui::Color32::from_white_alpha(7),
                                        egui::Color32::from_white_alpha(28),
                                    )
                                } else {
                                    (
                                        egui::Color32::from_black_alpha(10),
                                        egui::Color32::from_black_alpha(40),
                                    )
                                };
                                ui.painter().set(
                                    guide_shape,
                                    egui::Shape::Vec(vec![
                                        egui::Shape::rect_filled(rect, 0.0, fill),
                                        egui::Shape::line_segment(
                                            [
                                                egui::pos2(stop - 3.0, rect.top()),
                                                egui::pos2(stop - 3.0, rect.bottom()),
                                            ],
                                            egui::Stroke::new(1.0, edge),
                                        ),
                                    ]),
                                );
                            }
                            if let Some((_, flash, start)) = jump_mark {
                                let top = output
                                    .galley
                                    .pos_from_cursor(CCursor::new(start))
                                    .translate(output.galley_pos.to_vec2())
                                    .top();
                                let rect = egui::Rect::from_x_y_ranges(
                                    row_left..=row_right,
                                    top..=top + row_height,
                                );
                                let bar = egui::Rect::from_x_y_ranges(
                                    row_left..=row_left + 4.0,
                                    rect.y_range(),
                                );
                                self.jump_mark_visible = Some(
                                    ui.clip_rect().contains_rect(
                                        rect.shrink2(egui::vec2(0.0, 1.0))
                                            .with_max_x(row_left + 4.0),
                                    ),
                                );
                                let (fill, edge) = jump_mark_colors(dark, flash);
                                ui.painter().set(
                                    mark_shape,
                                    egui::Shape::Vec(vec![
                                        egui::Shape::rect_filled(rect, 0.0, fill),
                                        egui::Shape::rect_filled(bar, 0.0, edge),
                                    ]),
                                );
                            }
                            if output.response.changed() {
                                self.jump_mark = None;
                                self.mark_edited(now);
                                if enter_pressed
                                    && self.auto_indent
                                    && let Some(range) = output.cursor_range
                                    && let Some(at) = self.auto_indent_at(range.primary.index.0)
                                {
                                    self.select_request = Some((at, at));
                                    ui.ctx().request_repaint();
                                }
                            }
                            if let Some(range) = output.cursor_range {
                                self.cursor = self.line_col(range.primary.index.0);
                                if self.jump_mark.is_some_and(|(l, _)| l != self.cursor.0)
                                    && self.select_request.is_none()
                                    && self.refocus_frames == 0
                                {
                                    self.jump_mark = None;
                                }
                                if self.highlight_line {
                                    let caret = output
                                        .galley
                                        .pos_from_cursor(range.primary)
                                        .translate(output.galley_pos.to_vec2());
                                    let rect = egui::Rect::from_x_y_ranges(
                                        row_left..=row_right,
                                        caret.top()..=caret.top() + row_height,
                                    );
                                    ui.painter().set(
                                        highlight_shape,
                                        egui::Shape::rect_filled(
                                            rect,
                                            0.0,
                                            current_line_color(dark),
                                        ),
                                    );
                                }
                            }
                            if let Some(end) = scroll_to {
                                let rect = output
                                    .galley
                                    .pos_from_cursor(CCursor::new(end))
                                    .translate(output.galley_pos.to_vec2());
                                // Centre the line vertically, but horizontally
                                // only scroll as far as needed to show the text
                                // from the left edge to the cursor, so the gutter
                                // (address, bytes) stays visible.
                                let target = egui::Rect::from_x_y_ranges(
                                    row_left..=rect.right(),
                                    rect.top() - row_height * 2.0
                                        ..=rect.bottom() + row_height * 2.0,
                                );
                                ui.scroll_to_rect(target, Some(Align::Center));
                            }
                        });
                    });
            });
    }

    // ----- help bar -----------------------------------------------------------

    /// What the line with the cursor does: instruction (flags, every
    /// addressing mode with opcode, size and cycles on 6809 and 6309, the
    /// mode this line uses), directive, pragmas, or how lines are laid out.
    fn help_bar(&mut self, ui: &mut egui::Ui) {
        let dark = ui.visuals().dark_mode;
        let strong = ui.visuals().strong_text_color();
        let mono = |t: &str| RichText::new(t).monospace();
        let info = self.current_line_info();
        let (cpu, _) = self.cpu_at_cursor();
        let used = self.current_line_bytes().map(<[u8]>::to_vec);
        let line_cycles = self.current_line_cycles().map(str::to_owned);
        ui.add_space(4.0);
        for hint in self.line_hints(self.cursor.0) {
            ui.label(RichText::new(hint.message()).color(warn_color(dark)));
        }
        if let Some((name, value, uses)) = self.label_at(self.cursor.0) {
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new("Label").strong());
                ui.label(
                    mono(&name)
                        .strong()
                        .color(highlight::color(highlight::Kind::Label, dark)),
                );
                if let Some(v) = value {
                    ui.label(mono(&format!("= ${v:04X}")));
                }
                let used = match uses.as_slice() {
                    [] => "not used yet".to_owned(),
                    [one] => format!("used on line {one}"),
                    many if many.len() <= 8 => format!(
                        "used on lines {}",
                        many.iter()
                            .map(|l| l.to_string())
                            .collect::<Vec<_>>()
                            .join(", ")
                    ),
                    many => format!("used on {} lines", many.len()),
                };
                ui.label(RichText::new(used).weak());
                ui.label(
                    RichText::new("- names are case sensitive (Start and start differ)").weak(),
                );
            });
        }
        if let Some(text) = &info.missing_operand {
            ui.label(RichText::new(text).color(error_color(dark)));
        }
        match info.help {
            LineHelp::Layout => {
                ui.horizontal_wrapped(|ui| {
                    ui.label(RichText::new("Line layout:").strong());
                    ui.label(mono("label"));
                    ui.label(RichText::new("in column 1, Tab,").weak());
                    ui.label(mono("INSTRUCTION"));
                    ui.label(RichText::new("Tab").weak());
                    ui.label(mono("operand"));
                    ui.label(RichText::new("Tab").weak());
                    ui.label(mono("comment"));
                });
                ui.label(
                    RichText::new(
                        "No label? Start the line with Tab. The operand ends at the first blank; \
                         the rest is a comment (no ; needed). Lines starting with * or ; are comments.",
                    )
                    .weak(),
                );
                ui.label(
                    RichText::new(
                        "Numbers: $FF or 0FFH hex, %1010 binary, @17 octal, 'A character. Local labels \
                         contain @ or ? (loop@) and end at a blank line.",
                    )
                    .weak(),
                );
            }
            LineHelp::Directive(d, written) => {
                ui.horizontal_wrapped(|ui| {
                    ui.label(
                        mono(&written)
                            .strong()
                            .color(highlight::color(highlight::Kind::Directive, dark)),
                    );
                    ui.label(RichText::new("directive").weak());
                    if d.names.len() > 1 {
                        ui.label(RichText::new(format!("(also {})", d.names.join(", "))).weak());
                    }
                });
                ui.label(d.summary);
                ui.horizontal_wrapped(|ui| {
                    ui.label(RichText::new("Example:").weak());
                    ui.label(mono(d.example).color(strong));
                });
            }
            LineHelp::Pragmas(list) => {
                ui.label(RichText::new("Pragmas").strong());
                egui::Grid::new("help-pragmas")
                    .num_columns(2)
                    .spacing([14.0, 1.0])
                    .show(ui, |ui| {
                        for (name, help) in list.iter().take(5) {
                            ui.label(mono(name).color(strong));
                            match help {
                                Some(h) => ui.label(*h),
                                None => ui.label(
                                    RichText::new(
                                        "not a known lwasm pragma (an error unless *PRAGMA)",
                                    )
                                    .color(error_color(dark)),
                                ),
                            };
                            ui.end_row();
                        }
                    });
            }
            LineHelp::Other(word) => {
                ui.label(
                    RichText::new(format!(
                        "{word} is not a 6809/6309 instruction or lwasm directive: a macro call, or a typo."
                    ))
                    .color(highlight::color(highlight::Kind::Macro, dark)),
                );
            }
            LineHelp::Instruction(instruction) => {
                ui.horizontal_top(|ui| {
                    // The modes table needs ~440 px; the left part gets the rest.
                    let left = (ui.available_width() * 0.36).clamp(220.0, 360.0);
                    ui.allocate_ui_with_layout(
                        egui::vec2(left, ui.available_height()),
                        egui::Layout::top_down(Align::Min),
                        |ui| {
                            ui.set_width(left);
                            ui.horizontal_wrapped(|ui| {
                                ui.label(
                                    mono(instruction.name)
                                        .strong()
                                        .color(highlight::color(highlight::Kind::Mnemonic, dark)),
                                );
                                ui.label(instruction.summary);
                            });
                            match instruction.avail(cpu) {
                                Avail::Native => {}
                                Avail::Pragma(p) => {
                                    let on = self
                                        .options()
                                        .pragmas
                                        .iter()
                                        .any(|q| q.eq_ignore_ascii_case(p))
                                        || self.source.to_ascii_lowercase().contains(p);
                                    let text = format!(
                                        "Needs pragma {p} on the {} ({})",
                                        cpu.name(),
                                        if on {
                                            "on"
                                        } else {
                                            "not on: Options or PRAGMA line"
                                        }
                                    );
                                    ui.label(RichText::new(text).color(if on {
                                        ui.visuals().weak_text_color()
                                    } else {
                                        warn_color(dark)
                                    }));
                                }
                                Avail::No => {
                                    ui.label(
                                        RichText::new(format!(
                                            "Not available on the {} (choose CPU {} or PRAGMA {})",
                                            cpu.name(),
                                            other_cpu(cpu).name(),
                                            other_cpu(cpu).name()
                                        ))
                                        .color(error_color(dark)),
                                    );
                                }
                            }
                            ui.horizontal_wrapped(|ui| {
                                ui.label(RichText::new("Flags:").weak());
                                ui.label(crate::reference::describe_flags(instruction.flags));
                            });
                            if let Some(cycles) = &line_cycles {
                                ui.horizontal_wrapped(|ui| {
                                    ui.label(RichText::new("This line:").weak());
                                    ui.label(
                                        mono(&format!("{cycles} cycles")).color(cycles_color(dark)),
                                    );
                                    ui.label(
                                        RichText::new(format!(
                                            "(lwasm, {})",
                                            if cpu == Cpu::H6309 {
                                                "6309 native"
                                            } else {
                                                "6809"
                                            }
                                        ))
                                        .weak(),
                                    );
                                });
                            }
                        },
                    );
                    ui.separator();
                    // Scrolls sideways when the editor is narrow instead of
                    // drawing under the results panel.
                    ScrollArea::horizontal()
                        .id_salt("help-modes-scroll")
                        .auto_shrink([false, false])
                        .show(ui, |ui| {
                            egui::Grid::new("help-modes")
                                .num_columns(6)
                                .spacing([12.0, 1.0])
                                .show(ui, |ui| {
                                    for head in
                                        ["Mode", "Operand", "Opcode", "Bytes", "~6809", "~6309"]
                                    {
                                        ui.label(RichText::new(head).weak().small());
                                    }
                                    ui.end_row();
                                    let active_bg = ui.visuals().selection.bg_fill;
                                    let mut marked = false;
                                    for form in instruction.forms.iter().take(6) {
                                        let active = !marked
                                            && used
                                                .as_deref()
                                                .is_some_and(|b| form.matches(cpu, b));
                                        marked |= active;
                                        let cell = |text: String, weak: bool| {
                                            let rich = mono(&text);
                                            if active {
                                                rich.color(strong).background_color(active_bg)
                                            } else if weak {
                                                rich.weak()
                                            } else {
                                                rich
                                            }
                                        };
                                        let marker = if active { "> " } else { "  " };
                                        ui.label(cell(
                                            format!("{marker}{}", form.mode.name()),
                                            false,
                                        ))
                                        .on_hover_text(
                                            if active {
                                                "The mode this line uses"
                                            } else {
                                                "Addressing mode"
                                            },
                                        );
                                        ui.label(cell(form.mode.pattern().to_owned(), false));
                                        let opcode = form.opcode(cpu);
                                        ui.label(cell(
                                            if opcode.is_empty() {
                                                "-".into()
                                            } else {
                                                opcode.to_owned()
                                            },
                                            false,
                                        ));
                                        let bytes = form.bytes(cpu);
                                        ui.label(cell(
                                            if bytes.is_empty() {
                                                "-".into()
                                            } else {
                                                bytes.to_owned()
                                            },
                                            false,
                                        ));
                                        let c9 = form.cycles_6809;
                                        let c3 = form.cycles_6309;
                                        ui.label(cell(
                                            if c9.is_empty() {
                                                "-".into()
                                            } else {
                                                c9.to_owned()
                                            },
                                            cpu != Cpu::M6809,
                                        ));
                                        ui.label(cell(
                                            if c3.is_empty() {
                                                "-".into()
                                            } else {
                                                c3.to_owned()
                                            },
                                            cpu != Cpu::H6309,
                                        ));
                                        ui.end_row();
                                    }
                                });
                        });
                });
            }
        }
    }

    // ----- results panel ----------------------------------------------------

    fn results(&mut self, ui: &mut egui::Ui) {
        let dark = ui.visuals().dark_mode;
        if let Some(why) = self.assemble_blocked() {
            let root = self.root_of(self.active_tab());
            ui.label(RichText::new(why).color(warn_color(dark)));
            ui.label(
                RichText::new(
                    "This file is assembled as part of that file, so it has no results of \
                     its own. Your unsaved changes here are used when that file is assembled.",
                )
                .weak(),
            );
            if ui
                .button(format!("Go to {}", self.tab_name(root)))
                .on_hover_text("Show the results there")
                .clicked()
            {
                self.switch_to(root);
            }
            return;
        }
        ui.horizontal_wrapped(|ui| {
            let problems = if self.diagnostics.is_empty() {
                "Problems".to_owned()
            } else {
                format!("Problems ({})", self.diagnostics.len())
            };
            ui.selectable_value(&mut self.tab, ResultTab::Problems, problems);
            ui.selectable_value(&mut self.tab, ResultTab::Listing, "Listing");
            ui.selectable_value(
                &mut self.tab,
                ResultTab::Symbols,
                format!("Symbols ({})", self.symbols.len()),
            );
            ui.selectable_value(&mut self.tab, ResultTab::Memory, "Memory");
            ui.selectable_value(&mut self.tab, ResultTab::Output, "lwasm");
        });
        ui.separator();
        match self.tab {
            ResultTab::Problems => self.problems_tab(ui, dark),
            ResultTab::Listing => self.listing_tab(ui),
            ResultTab::Symbols => self.symbols_tab(ui),
            ResultTab::Memory => self.memory_tab(ui),
            ResultTab::Output => self.output_tab(ui),
        }
    }

    fn problems_tab(&mut self, ui: &mut egui::Ui, dark: bool) {
        if !self.assembled_once {
            ui.label("Press Assemble (F7) to check the program with lwasm.");
            return;
        }
        if self.diagnostics.is_empty() {
            ui.label(RichText::new("No problems found.").color(ok_color(dark)));
            ui.add_space(4.0);
            ui.label(self.summary());
            return;
        }
        ui.label(RichText::new("Click a problem to go to its line (F8: next problem).").weak());
        if self
            .diagnostics
            .iter()
            .any(|d| d.is_error() && !d.message.starts_with("Undefined symbol"))
        {
            ui.label(
                RichText::new(
                    "lwasm stops after errors in its first pass; more errors (such as undefined \
                     symbols) may show up once these are fixed.",
                )
                .weak()
                .small(),
            );
        }
        ui.add_space(4.0);
        let mut jump = None;
        ScrollArea::vertical()
            .id_salt("problems")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                for diagnostic in &self.diagnostics {
                    let (color, word) = match diagnostic.severity {
                        Severity::Error => (error_color(dark), "error"),
                        Severity::Warning => (warn_color(dark), "warning"),
                    };
                    let text = RichText::new(format!(
                        "{:<10} {word}: {}",
                        diagnostic.place(),
                        diagnostic.message
                    ))
                    .monospace()
                    .color(color);
                    let hover = match (&diagnostic.file, diagnostic.editor_line) {
                        (Some(file), Some(line)) => format!(
                            "In {file}; click to go to line {line}, where it is included or defined"
                        ),
                        (Some(file), None) => format!("In {file}"),
                        (None, Some(line)) => format!("Click to go to line {line}"),
                        (None, None) => "Message from lwasm".into(),
                    };
                    let response = ui
                        .add(egui::Button::selectable(false, text).frame_when_inactive(false))
                        .on_hover_text(hover);
                    if response.clicked() {
                        jump = Some((
                            diagnostic.file.clone(),
                            diagnostic.line,
                            diagnostic.editor_line,
                        ));
                    }
                }
            });
        if let Some((file, line, editor_line)) = jump {
            self.go_to_problem(file.as_deref(), line, editor_line);
        }
    }

    /// A problem inside an INCLUDE file that is open in a tab goes to that
    /// tab and line; otherwise to the line in this file.
    fn go_to_problem(
        &mut self,
        file: Option<&str>,
        line: Option<usize>,
        editor_line: Option<usize>,
    ) {
        if let (Some(file), Some(line)) = (file, line) {
            let wanted = file.replace('/', "\\").to_lowercase();
            let tab = (0..self.tab_count()).find(|&i| {
                i != self.active_tab()
                    && self.tab_path(i).is_some_and(|p| {
                        let p = crate::gui::normalized(p);
                        p == wanted || p.ends_with(&format!("\\{wanted}"))
                    })
            });
            if let Some(tab) = tab {
                self.switch_to(tab);
                self.jump_to_line(line);
                return;
            }
        }
        if let Some(line) = editor_line {
            self.jump_to_line(line);
        }
    }

    fn listing_tab(&mut self, ui: &mut egui::Ui) {
        if self.listing.is_empty() {
            ui.label(if self.error_count() > 0 {
                "lwasm writes no listing while there are errors."
            } else {
                "Assemble to see the listing."
            });
            return;
        }
        ui.horizontal(|ui| {
            if ui
                .button("Copy")
                .on_hover_text("Copy the listing to the clipboard")
                .clicked()
            {
                ui.ctx().copy_text(
                    self.listing
                        .replace(super::super::lwasm::MAIN_NAME, &self.source_name()),
                );
                self.status = "Listing copied to the clipboard".into();
            }
            ui.label(RichText::new("Address, bytes, (file):line, [cycles], source").weak());
        });
        let text = super::expand_tabs(
            &self
                .listing
                .replace(crate::lwasm::MAIN_NAME, &self.source_name()),
        );
        ScrollArea::both()
            .id_salt("listing")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.add(
                    egui::Label::new(RichText::new(text).monospace())
                        .extend()
                        .selectable(true),
                );
            });
    }

    fn symbols_tab(&mut self, ui: &mut egui::Ui) {
        if self.symbols.is_empty() {
            ui.label("No symbols yet. Labels and EQU names appear here after assembling.");
            return;
        }
        ui.horizontal(|ui| {
            ui.label("Filter");
            ui.add(
                egui::TextEdit::singleline(&mut self.symbol_filter)
                    .desired_width(160.0)
                    .hint_text("name"),
            );
        });
        let filter = self.symbol_filter.to_ascii_uppercase();
        let mut jump = None;
        ScrollArea::vertical()
            .id_salt("symbols")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                egui::Grid::new("symbol-grid")
                    .striped(true)
                    .num_columns(4)
                    .show(ui, |ui| {
                        ui.label(RichText::new("Name").strong());
                        ui.label(RichText::new("Hex").strong());
                        ui.label(RichText::new("Decimal").strong());
                        ui.label(RichText::new("Kind").strong());
                        ui.end_row();
                        for symbol in &self.symbols {
                            if !filter.is_empty()
                                && !symbol.name.to_ascii_uppercase().contains(&filter)
                            {
                                continue;
                            }
                            if ui
                                .link(RichText::new(&symbol.name).monospace())
                                .on_hover_text("Go to the definition")
                                .clicked()
                            {
                                jump = Some(symbol.name.clone());
                            }
                            ui.monospace(format!("${:04X}", symbol.value));
                            ui.monospace(symbol.value.to_string());
                            let kind = match symbol.flags.as_str() {
                                "G" => "global",
                                "L" => "local",
                                other => other,
                            };
                            ui.label(RichText::new(kind).weak());
                            ui.end_row();
                        }
                    });
            });
        if let Some(name) = jump {
            match self.definition_line(&name) {
                Some(line) => {
                    self.jump_to_line(line);
                }
                None => self.status = format!("{name} is defined in an INCLUDE file or a macro"),
            }
        }
    }

    fn memory_tab(&mut self, ui: &mut egui::Ui) {
        if self.placed.is_empty() {
            ui.label("No code or data yet.");
            return;
        }
        let dark = ui.visuals().dark_mode;
        let font = FontId::monospace(self.font_size + 2.0);
        let weak = ui.visuals().weak_text_color();
        let role_color = |role: ByteRole| match role {
            ByteRole::Opcode => highlight::color(highlight::Kind::Mnemonic, dark),
            ByteRole::Operand => highlight::color(highlight::Kind::Number, dark),
            ByteRole::Data => highlight::color(highlight::Kind::Str, dark),
        };
        let entry_bg = if dark {
            Color32::from_rgb(90, 70, 20)
        } else {
            Color32::from_rgb(255, 225, 140)
        };
        ui.horizontal_wrapped(|ui| {
            for (role, label) in [
                (ByteRole::Opcode, "opcode"),
                (ByteRole::Operand, "operand"),
                (ByteRole::Data, "data (FCB, FCC, ...)"),
            ] {
                ui.label(RichText::new(label).color(role_color(role)).strong());
            }
            ui.label(RichText::new("entry point").background_color(entry_bg));
            ui.label(RichText::new("-- unused").color(weak));
        });
        ui.label(RichText::new("Click a byte to go to the line that made it.").weak());
        ui.add_space(4.0);

        let format = |color: Color32| egui::TextFormat::simple(font.clone(), color);
        let mut jump = None;
        self.memory_rows.clear();
        ScrollArea::both()
            .id_salt("memory")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                let mut header = egui::text::LayoutJob::default();
                header.append("Addr  +0 +1 +2 +3 +4 +5 +6 +7  ASCII", 0.0, format(weak));
                ui.add(egui::Label::new(header).extend());
                for (address, cells) in self.memory_cells() {
                    let mut job = egui::text::LayoutJob::default();
                    job.append(
                        &format!("{:04X}  ", address & 0xFFFF),
                        0.0,
                        format(address_color(dark)),
                    );
                    for cell in &cells {
                        match cell {
                            Some(cell) => {
                                let mut f = format(role_color(cell.role));
                                if cell.entry {
                                    f.background = entry_bg;
                                }
                                job.append(&format!("{:02X}", cell.value), 0.0, f);
                                job.append(" ", 0.0, format(weak));
                            }
                            None => job.append("-- ", 0.0, format(weak)),
                        }
                    }
                    job.append(" ", 0.0, format(weak));
                    for cell in &cells {
                        let (text, color) = match cell {
                            Some(c) if (0x20..0x7F).contains(&c.value) => (
                                (c.value as char).to_string(),
                                if c.role == ByteRole::Data {
                                    role_color(ByteRole::Data)
                                } else {
                                    weak
                                },
                            ),
                            Some(_) => (".".to_owned(), weak),
                            None => (" ".to_owned(), weak),
                        };
                        job.append(&text, 0.0, format(color));
                    }
                    let first_line = cells.iter().flatten().map(|c| c.line).next();
                    let galley = ui.fonts_mut(|f| f.layout_job(job));
                    let response = ui.add(
                        // Not selectable: a text selection would swallow a
                        // click where the mouse moves a little.
                        egui::Label::new(galley.clone())
                            .extend()
                            .selectable(false)
                            .sense(egui::Sense::click()),
                    );
                    self.memory_rows.push((address, response.rect));
                    let origin = response.rect.min;
                    let cell_at = |pos: egui::Pos2| {
                        let column = galley.cursor_from_pos(pos - origin).index.0;
                        let left = galley.pos_from_cursor(CCursor::new(column)).left();
                        let column = if pos.x - origin.x < left {
                            column.saturating_sub(1)
                        } else {
                            column
                        };
                        super::memory_cell_at_column(column).and_then(|i| cells[i])
                    };
                    let pointed = response.hover_pos().and_then(cell_at);
                    let response = match pointed {
                        Some(cell) => response
                            .on_hover_text(format!("Line {} (click to go there)", cell.line)),
                        None => response,
                    };
                    if response.hovered() {
                        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                    }
                    if response.clicked() {
                        jump = response
                            .interact_pointer_pos()
                            .and_then(cell_at)
                            .map(|c| c.line)
                            .or(first_line);
                    }
                }
            });
        if let Some(line) = jump {
            self.jump_to_line(line);
        }
    }

    /// What lwasm was asked to do and what it printed.
    fn output_tab(&mut self, ui: &mut egui::Ui) {
        let Some(run) = &self.last_run else {
            ui.label("lwasm has not run yet.");
            return;
        };
        let mut copy = None;
        ScrollArea::both()
            .id_salt("lwasm-output")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.label(RichText::new("Last run").strong());
                ui.label(
                    RichText::new(format!(
                        "exit code {}, {} ms",
                        run.exit_code
                            .map_or_else(|| "-".to_owned(), |c| c.to_string()),
                        run.elapsed.as_millis()
                    ))
                    .weak(),
                );
                ui.add(
                    egui::Label::new(RichText::new(&run.command).monospace())
                        .wrap()
                        .selectable(true),
                );
                ui.label(
                    RichText::new(
                        "The editor text is assembled from a temporary copy; the source folder \
                         is searched first for INCLUDE files.",
                    )
                    .weak()
                    .small(),
                );
                if !self.last_export_command.is_empty() {
                    ui.add_space(6.0);
                    ui.horizontal(|ui| {
                        ui.label(RichText::new("Last export, as a command line").strong());
                        if ui.small_button("Copy").clicked() {
                            copy = Some(self.last_export_command.clone());
                        }
                    });
                    ui.add(
                        egui::Label::new(RichText::new(&self.last_export_command).monospace())
                            .wrap()
                            .selectable(true),
                    );
                }
                for (title, text) in [
                    ("Messages (stderr)", &run.stderr),
                    ("Output (stdout)", &run.stdout),
                ] {
                    if !text.trim().is_empty() {
                        ui.add_space(6.0);
                        ui.label(RichText::new(title).strong());
                        ui.add(
                            egui::Label::new(RichText::new(text.replace('\r', "")).monospace())
                                .extend()
                                .selectable(true),
                        );
                    }
                }
            });
        if let Some(text) = copy {
            ui.ctx().copy_text(text);
            self.status = "Command line copied".into();
        }
    }

    // ----- small windows ----------------------------------------------------

    fn options_window(&mut self, ctx: &egui::Context) {
        if !self.show_options {
            return;
        }
        let mut open = true;
        let dark = ctx.global_style().visuals.dark_mode;
        let before = self.options();
        let center = ctx.content_rect().center();
        egui::Window::new("lwasm options")
            .collapsible(false)
            .resizable(true)
            .default_width(560.0)
            .open(&mut open)
            .pivot(egui::Align2::CENTER_CENTER)
            .default_pos(center)
            .show(ctx, |ui| {
                egui::Grid::new("options-grid")
                    .num_columns(2)
                    .spacing([10.0, 6.0])
                    .show(ui, |ui| {
                        ui.label("lwasm.exe");
                        ui.horizontal(|ui| {
                            let response = ui.add_sized(
                                [320.0, 20.0],
                                egui::TextEdit::singleline(&mut self.lwasm_path)
                                    .hint_text("automatic"),
                            );
                            if response.lost_focus() {
                                self.locate_lwasm();
                                self.invalidate();
                            }
                            if ui.button("Browse...").clicked() {
                                self.browse_lwasm();
                            }
                            if ui
                                .button("Find")
                                .on_hover_text(
                                    "Clear the box and look beside this program, in \
                                     C:\\Programs\\lwtools and on the PATH",
                                )
                                .clicked()
                            {
                                self.lwasm_path.clear();
                                self.locate_lwasm();
                                self.invalidate();
                            }
                        });
                        ui.end_row();
                        ui.label("");
                        match &self.lwasm_exe {
                            Some(exe) => ui.label(
                                RichText::new(format!(
                                    "Using {} ({})",
                                    exe.display(),
                                    self.lwasm_version
                                ))
                                .color(ok_color(dark)),
                            ),
                            None => ui.label(
                                RichText::new("lwasm.exe not found. Get LWTOOLS from lwtools.ca and choose lwasm.exe with Browse.")
                                    .color(error_color(dark)),
                            ),
                        };
                        ui.end_row();

                        ui.label("Pragmas");
                        ui.add_sized(
                            [420.0, 20.0],
                            egui::TextEdit::singleline(&mut self.pragmas_text)
                                .hint_text("e.g. autobranchlength, cescapes"),
                        )
                        .on_hover_text("--pragma=: comma-separated; 6800compat is the toolbar box");
                        ui.end_row();

                        ui.label("");
                        egui::Grid::new("quick-pragmas")
                            .num_columns(3)
                            .spacing([12.0, 2.0])
                            .show(ui, |ui| {
                                for (i, p) in QUICK_PRAGMAS.iter().enumerate() {
                                    let mut list = crate::lwasm::split_list(&self.pragmas_text);
                                    let mut on = list.iter().any(|q| q.eq_ignore_ascii_case(p));
                                    let response = ui.checkbox(&mut on, *p);
                                    let response = match crate::reference::pragma_help(p) {
                                        Some(h) => response.on_hover_text(h),
                                        None => response,
                                    };
                                    if response.changed() {
                                        if on {
                                            list.push((*p).to_owned());
                                        } else {
                                            list.retain(|q| !q.eq_ignore_ascii_case(p));
                                        }
                                        self.pragmas_text = list.join(", ");
                                    }
                                    if i % 3 == 2 {
                                        ui.end_row();
                                    }
                                }
                            });
                        ui.end_row();

                        ui.label("Defines");
                        ui.add_sized(
                            [420.0, 20.0],
                            egui::TextEdit::singleline(&mut self.defines_text)
                                .hint_text("e.g. DEBUG, RAMTOP=$7FFF"),
                        )
                        .on_hover_text("--define=SYM or SYM=VALUE, like SET in the source");
                        ui.end_row();

                        ui.label("Include folders");
                        ui.vertical(|ui| {
                            ui.add_sized(
                                [420.0, 48.0],
                                egui::TextEdit::multiline(&mut self.include_dirs_text)
                                    .hint_text("one folder per line (the source folder is always searched first)"),
                            );
                            if ui.button("Add folder...").clicked() {
                                self.add_include_dir_dialog();
                            }
                        });
                        ui.end_row();

                        ui.label("Other options");
                        ui.add_sized(
                            [420.0, 20.0],
                            egui::TextEdit::singleline(&mut self.extra_args_text)
                                .hint_text("passed to lwasm as typed, e.g. --no-warn=..."),
                        );
                        ui.end_row();

                        ui.label("Export also writes");
                        ui.horizontal(|ui| {
                            ui.checkbox(&mut self.export_listing, "listing (.lst)");
                            ui.checkbox(&mut self.export_map, "map (.map)");
                            ui.checkbox(&mut self.export_symbols, "symbols (.sym)");
                        });
                        ui.end_row();
                    });
                ui.separator();
                ui.label(RichText::new("lwasm options now:").weak());
                ui.add(
                    egui::Label::new(
                        RichText::new(self.options().base_args().join(" ")).monospace(),
                    )
                    .wrap()
                    .selectable(true),
                );
            });
        if self.options() != before {
            self.invalidate();
        }
        self.show_options = open;
    }

    fn dialogs(&mut self, ctx: &egui::Context) {
        let center = ctx.content_rect().center();

        if let Some(action) = self.pending.clone() {
            let mut choice = None;
            egui::Window::new("Unsaved changes")
                .collapsible(false)
                .resizable(false)
                .pivot(egui::Align2::CENTER_CENTER)
                .default_pos(center)
                .show(ctx, |ui| {
                    ui.label(format!("Save changes to {} first?", self.source_name()));
                    ui.add_space(8.0);
                    ui.horizontal(|ui| {
                        if ui.button("Save").clicked() {
                            choice = Some(0);
                        }
                        if ui.button("Don't save").clicked() {
                            choice = Some(1);
                        }
                        if ui.button("Cancel").clicked() {
                            choice = Some(2);
                        }
                    });
                });
            match choice {
                Some(0) => {
                    if self.save() {
                        self.pending = None;
                        self.run(ctx, action);
                    }
                }
                Some(1) => {
                    self.pending = None;
                    self.dirty = false;
                    self.run(ctx, action);
                }
                Some(2) => self.pending = None,
                _ => {}
            }
        }

        if self.goto_open {
            let mut open = true;
            let mut go = false;
            egui::Window::new("Go to line")
                .collapsible(false)
                .resizable(false)
                .open(&mut open)
                .pivot(egui::Align2::CENTER_CENTER)
                .default_pos(center)
                .show(ctx, |ui| {
                    ui.horizontal(|ui| {
                        ui.label("Line");
                        let response = ui.add(
                            egui::TextEdit::singleline(&mut self.goto_text).desired_width(80.0),
                        );
                        response.request_focus();
                        if response.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
                            go = true;
                        }
                        if ui.button("Go").clicked() {
                            go = true;
                        }
                    });
                });
            if go {
                if let Ok(line) = self.goto_text.trim().parse::<usize>()
                    && self.jump_to_line(line)
                {
                    open = false;
                } else {
                    self.status = format!("No line {}", self.goto_text.trim());
                }
            }
            if ctx.input(|i| i.key_pressed(Key::Escape)) {
                open = false;
            }
            self.goto_open = open;
        }

        if self.show_keys {
            let mut open = true;
            egui::Window::new("Keys and tips")
                .collapsible(false)
                .open(&mut open)
                .pivot(egui::Align2::CENTER_CENTER)
                .default_pos(center)
                .show(ctx, |ui| {
                    egui::Grid::new("keys").striped(true).show(ui, |ui| {
                        for (key, what) in KEYS_HELP {
                            ui.monospace(*key);
                            ui.label(*what);
                            ui.end_row();
                        }
                    });
                    ui.add_space(8.0);
                    ui.label(RichText::new("Tips").strong());
                    for tip in [
                        "- Errors are underlined red (warnings amber) and listed under Problems; click one to jump to it.",
                        "- The column beside the source shows each line's address, bytes and clock cycles, from lwasm's listing.",
                        "- Messages from INCLUDE files go to the INCLUDE line; messages from macros to the macro definition.",
                        "- lwasm stops after first-pass errors, so fixing those can reveal more (e.g. undefined symbols).",
                        "- Click a name under Symbols to jump to where it is defined.",
                        "- Drop a source file on the window to open it.",
                        "- Fields: label in column 1, then instruction, operand, comment. The operand ends at the first blank.",
                        "- The lwasm tab shows the exact command and everything lwasm printed.",
                    ] {
                        ui.label(tip);
                    }
                });
            self.show_keys = open;
        }

        if self.show_about {
            let mut open = true;
            egui::Window::new(format!("About {APP_NAME}"))
                .collapsible(false)
                .resizable(false)
                .open(&mut open)
                .pivot(egui::Align2::CENTER_CENTER)
                .default_pos(center)
                .show(ctx, |ui| {
                    ui.heading(APP_NAME);
                    ui.label(format!(
                        "Version {} ({})",
                        env!("CARGO_PKG_VERSION"),
                        if cfg!(debug_assertions) {
                            "debug"
                        } else {
                            "release"
                        }
                    ));
                    ui.label(env!("CARGO_PKG_DESCRIPTION"));
                    ui.label(
                        "The assembling is done by lwasm.exe from LWTOOLS by William Astle \
                         (lwtools.ca, GPL-3.0), which this editor runs as a separate program.",
                    );
                    if !self.lwasm_version.is_empty() {
                        ui.label(format!("Found: {}", self.lwasm_version));
                    }
                    ui.label(
                        "Instruction summaries: Darren Atkinson, 6809/6309 Programmers \
                         Reference (2009); opcodes and cycles measured with lwasm.",
                    );
                    let exe = std::env::current_exe()
                        .ok()
                        .and_then(|p| p.file_name().map(|n| n.to_string_lossy().into_owned()))
                        .unwrap_or_default();
                    ui.label(format!("Program: {exe}"));
                });
            self.show_about = open;
        }
    }

    fn update_title(&mut self, ctx: &egui::Context) {
        let title = self.window_title();
        if title != self.title_shown {
            ctx.send_viewport_cmd(egui::ViewportCommand::Title(title.clone()));
            self.title_shown = title;
        }
    }

    fn handle_dropped_files(&mut self, ctx: &egui::Context) {
        let dropped: Vec<PathBuf> = ctx.input(|i| {
            i.raw
                .dropped_files
                .iter()
                .map(|f| f.path().to_path_buf())
                .filter(|p| !p.as_os_str().is_empty())
                .collect()
        });
        for path in dropped {
            self.request_and_run(ctx, Pending::Open(Some(path)));
        }
    }

    fn handle_close_request(&mut self, ctx: &egui::Context) {
        if ctx.input(|i| i.viewport().close_requested())
            && !self.quit_confirmed
            && !self.unattended
            && let Some(i) = self.first_dirty_tab()
        {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            self.switch_to(i);
            self.pending = Some(Pending::Quit);
        }
    }
}

fn other_cpu(cpu: Cpu) -> Cpu {
    match cpu {
        Cpu::M6809 => Cpu::H6309,
        Cpu::H6309 => Cpu::M6809,
    }
}

impl eframe::App for EditorApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        self.apply_theme(&ctx);
        ui.set_style(ctx.global_style());
        self.handle_close_request(&ctx);
        self.handle_dropped_files(&ctx);
        self.handle_shortcuts(&ctx);

        let now = ctx.input(|i| i.time);
        if let Some(wait) = self.auto_assemble_tick(now) {
            ctx.request_repaint_after(std::time::Duration::from_secs_f64(wait));
        }

        egui::Panel::top("menu").show(ui, |ui| self.menu_bar(ui));
        egui::Panel::top("toolbar").show(ui, |ui| {
            ui.add_space(2.0);
            self.toolbar(ui);
            ui.add_space(2.0);
        });
        egui::Panel::bottom("status").show(ui, |ui| self.status_bar(ui));
        egui::Panel::right("results")
            .resizable(true)
            .default_size(460.0)
            .min_size(260.0)
            .show(ui, |ui| self.results(ui));
        if self.show_help {
            let row = ctx.fonts_mut(|f| f.row_height(&FontId::proportional(14.0)));
            egui::Panel::bottom("help-bar")
                .resizable(false)
                .exact_size(row * 7.0 + 14.0)
                .show(ui, |ui| self.help_bar(ui));
        }
        egui::CentralPanel::default().show(ui, |ui| self.editor(ui));

        self.options_window(&ctx);
        self.dialogs(&ctx);
        self.update_title(&ctx);
    }

    fn save(&mut self, storage: &mut dyn eframe::Storage) {
        if !self.unattended {
            eframe::set_value(storage, SETTINGS_KEY, &self.settings());
        }
    }

    fn clear_color(&self, visuals: &egui::Visuals) -> [f32; 4] {
        visuals.panel_fill.to_normalized_gamma_f32()
    }
}

pub const SETTINGS_KEY: &str = "lwasm-editor-settings";
