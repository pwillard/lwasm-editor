#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use std::env;
use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use eframe::egui;
use lwasm_editor::gui::{
    APP_NAME, EditorApp, NEW_FILE_TEMPLATE, ResultTab, SETTINGS_KEY, Settings,
};
use lwasm_editor::lwasm::{Cpu, Format};
use lwasm_editor::reference::LineHelp;

fn icon() -> egui::IconData {
    eframe::icon_data::from_png_bytes(include_bytes!("../../assets/icon.png"))
        .expect("assets/icon.png is a valid PNG")
}

fn main() -> eframe::Result {
    if env::args().any(|arg| arg == "--self-test") {
        return run_self_test();
    }
    if env::args().nth(1).as_deref() == Some("--doc-shots") {
        return run_doc_shots();
    }
    let source_path = env::args().nth(1).map(PathBuf::from);

    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title(APP_NAME)
            .with_inner_size([1320.0, 820.0])
            .with_min_inner_size([780.0, 440.0])
            .with_drag_and_drop(true)
            .with_icon(icon()),
        ..Default::default()
    };
    eframe::run_native(
        APP_NAME,
        options,
        Box::new(move |cc| {
            let mut app = EditorApp::new(NEW_FILE_TEMPLATE.to_owned());
            let mut settings = None;
            if let Some(storage) = cc.storage
                && let Some(saved) = eframe::get_value::<Settings>(storage, SETTINGS_KEY)
            {
                app.apply_settings(&saved);
                settings = Some(saved);
            }
            let restored =
                source_path.is_none() && settings.as_ref().is_some_and(|s| app.restore_tabs(s));
            match source_path {
                Some(path) => {
                    if let Err(error) = app.open_file(&path) {
                        app.status = error;
                    }
                }
                None if restored => {}
                None => {
                    app.new_document();
                    app.status = match &app.lwasm_exe {
                        Some(_) => "Ready - type a program, or File > Open".into(),
                        None => "lwasm.exe not found: set it in Build > lwasm options".into(),
                    };
                    if app.lwasm_exe.is_none() {
                        app.show_options = true;
                    }
                }
            }
            Ok(Box::new(app))
        }),
    )
}

// ----- self-test ---------------------------------------------------------------

static SELF_TEST_OK: AtomicBool = AtomicBool::new(true);

const BAD_SOURCE: &str = "\
; self-test program
COUNT\tEQU\t3
\tORG\t$1000
start\tLDA\t#COUNT
loop@\tDECA\t\tcount down
\tBNE\tloop@
\tLDX\t#msg
\tJMP\tnowhere
msg\tFCC\t/HELLO WORLD/
\tEND\tstart
";

const INCLUDE_MAIN: &str = "\
\tORG\t$2000
\tJSR\tsub
\tINCLUDE\tsubs.asm
\tEND
";

const MACRO_SOURCE: &str = "\
\tORG\t$3000
print\tMACRO
\tLDX\t#\\1
\tJSR\tout
\tENDM
\tprint\tmsg
out\tRTS
msg\tFCN\t/OK/
\tPRAGMA\t6309
\tLDW\t#1
";

const TABS_HELLO: &str = "\
CHROUT\tEQU\t$A002
SCREEN\tEQU\t$0400
BLANK\tEQU\t$60
\tORG\t$3F00
start\tJSR\tcls
\tLDX\t#message
loop@\tLDA\t,X+
\tBEQ\tdone@
\tJSR\t[CHROUT]
\tBRA\tloop@
done@\tRTS
message\tFCC\t/HELLO FROM LWASM/
\tFCB\t13,0
\tINCLUDE\tscreen.asm
\tEND\tstart
";

const TABS_SCREEN: &str = "\
cls\tLDX\t#SCREEN
\tLDD\t#BLANK*256+BLANK
next@\tSTD\t,X++
\tCMPX\t#SCREEN+512
\tBLO\tnext@
\tRTS
";

/// A file "dropped" on the window by the self-test.
#[derive(Debug)]
struct TestDrop(PathBuf);

impl egui::DroppedFile for TestDrop {
    fn path(&self) -> &std::path::Path {
        &self.0
    }
    fn bytes(&self) -> Result<Vec<u8>, String> {
        fs::read(&self.0).map_err(|e| e.to_string())
    }
}
/// Label checks and Shift+Enter (line 6 is typed by the test).
const LABEL_SOURCE: &str = "; label test\n\tpragma\t6309\n\tORG\t$3F00\nStart\n\tldq\t#1000\n\tdivq\t#10\n  begin\n\tBRA\tnext\n\tEND\tstart\n";

struct SelfTest {
    app: EditorApp,
    frame: u32,
    dir: PathBuf,
    shots: Option<PathBuf>,
    log: Arc<Mutex<Vec<String>>>,
    inject: Vec<egui::Event>,
    bytes_before: usize,
    done_at: Option<u32>,
    hover_since: Option<f64>,
    closing_at: Option<u32>,
    long_at: Option<u32>,
    click_at: Option<egui::Pos2>,
    tabs_phase: u32,
    tabs_wait: u32,
    hello_bytes: usize,
    drop_before: usize,
    drop_file: Option<PathBuf>,
    label_at: Option<u32>,
}

impl SelfTest {
    fn check(&self, ok: bool, what: &str) {
        if !ok {
            SELF_TEST_OK.store(false, Ordering::SeqCst);
        }
        let line = format!("{} {what}", if ok { "PASS" } else { "FAIL" });
        self.log.lock().unwrap().push(line);
    }

    /// The screenshot shows the NEXT frame, so change state a step earlier.
    fn shot(&self, ctx: &egui::Context, name: &str) {
        let Some(dir) = self.shots.clone() else {
            return;
        };
        let path = dir.join(format!("{name}.png"));
        let log = self.log.clone();
        ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(
            egui::ScreenshotCallback::new(move |image| {
                let [w, h] = image.size;
                let rgba: Vec<u8> = image.pixels.iter().flat_map(|c| c.to_array()).collect();
                let saved = image::RgbaImage::from_raw(w as u32, h as u32, rgba)
                    .is_some_and(|img| img.save(&path).is_ok());
                log.lock()
                    .unwrap()
                    .push(format!("shot {} saved={saved}", path.display()));
            }),
        ));
    }

    fn click(&mut self, pos: egui::Pos2, pressed: bool) {
        let button = egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        self.inject = vec![egui::Event::PointerMoved(pos), button];
    }

    /// Several files in tabs; an INCLUDE file can only be assembled through
    /// the file that includes it, and its unsaved text is used.
    fn tabs_step(&mut self, ctx: &egui::Context) {
        let bytes_of = |app: &EditorApp, i: usize| {
            let summary = app.tab_state(i).4;
            summary
                .split_whitespace()
                .next()
                .and_then(|n| n.parse::<usize>().ok())
                .unwrap_or(0)
        };
        self.tabs_wait += 1;
        let wait = self.tabs_wait;
        let next = |test: &mut Self| {
            test.tabs_phase += 1;
            test.tabs_wait = 0;
        };
        match self.tabs_phase {
            1 if wait > 4 => {
                let hello = self.dir.join("hello.asm");
                let screen = self.dir.join("screen.asm");
                fs::write(&hello, TABS_HELLO).unwrap();
                fs::write(&screen, TABS_SCREEN).unwrap();
                self.app.tab = ResultTab::Problems;
                let before = self.app.tab_count();
                let opened =
                    self.app.open_file(&hello).is_ok() && self.app.open_file(&screen).is_ok();
                let (h, s) = (
                    self.app.tab_index_of_path(&hello).unwrap_or(0),
                    self.app.tab_index_of_path(&screen).unwrap_or(0),
                );
                self.check(
                    opened && self.app.tab_count() == before + 2 && self.app.active_tab() == s,
                    &format!("two more files open in tabs: {} tabs", self.app.tab_count()),
                );
                self.app.switch_to(h);
                self.app.set_watched(true);
                self.hello_bytes = bytes_of(&self.app, h);
                self.app.switch_to(s);
                let blocked = self.app.assemble_blocked().unwrap_or_default();
                self.check(
                    blocked.contains("included by hello.asm"),
                    &format!("include tab cannot be assembled: {blocked:?}"),
                );
                self.check(
                    self.app.watched_root() == Some(h) && self.hello_bytes == 49,
                    &format!(
                        "hello.asm assembled as you type, {} bytes",
                        self.hello_bytes
                    ),
                );
                self.app.assemble_now();
                self.check(
                    !self.app.assembled_once,
                    "F7 in the include tab does not assemble it",
                );
                // Unsaved edit in the include tab.
                self.app.source = self.app.source.replace("\tRTS", "\tNOP\n\tRTS");
                self.app.mark_edited(ctx.input(|i| i.time));
                next(self);
            }
            2 => {
                let h = self
                    .app
                    .tab_index_of_path(&self.dir.join("hello.asm"))
                    .unwrap_or(0);
                let (_, _, _, stale, _) = self.app.tab_state(h);
                if !stale && bytes_of(&self.app, h) != self.hello_bytes {
                    self.check(
                        bytes_of(&self.app, h) == self.hello_bytes + 1,
                        &format!(
                            "edit in the include tab re-ran hello.asm with the unsaved text: {}",
                            self.app.tab_state_text(h)
                        ),
                    );
                    next(self);
                } else if wait > 300 {
                    self.check(false, "edit in the include tab re-ran hello.asm");
                    next(self);
                }
            }
            3 if wait == 10 => self.shot(ctx, "14-tabs-include"),
            3 if wait == 14 => {
                // A real click on the hello.asm tab.
                let h = self
                    .app
                    .tab_index_of_path(&self.dir.join("hello.asm"))
                    .unwrap_or(0);
                match self.app.tab_rects.get(h).copied() {
                    Some(rect) => {
                        self.click_at = Some(rect.center());
                        self.click(rect.center(), true);
                    }
                    None => self.check(false, "tab buttons drawn"),
                }
            }
            3 if wait == 17 => {
                if let Some(pos) = self.click_at {
                    self.click(pos, false);
                }
            }
            3 if wait == 24 => {
                let h = self
                    .app
                    .tab_index_of_path(&self.dir.join("hello.asm"))
                    .unwrap_or(99);
                self.check(
                    self.app.active_tab() == h
                        && self.app.source_name() == "hello.asm"
                        && self.app.assemble_blocked().is_none(),
                    &format!("click on a tab switches to it: {}", self.app.source_name()),
                );
                let s = self
                    .app
                    .tab_index_of_path(&self.dir.join("screen.asm"))
                    .unwrap_or(0);
                self.check(
                    self.app.tab_source(s).contains("\tNOP\n\tRTS") && self.app.tab_dirty(s),
                    "the include tab kept its unsaved text",
                );
                // Closing a changed tab asks first (outside the self-test).
                self.app.unattended = false;
                let id = self.app.tab_id(s);
                let asked = self
                    .app
                    .request(lwasm_editor::gui::Pending::Close(id))
                    .is_none()
                    && self.app.pending.is_some()
                    && self.app.source_name() == "screen.asm";
                self.app.pending = None;
                self.app.unattended = true;
                self.check(asked, "closing a changed tab asks first");
                let tabs = self.app.tab_count();
                self.app.close_tab_now(self.app.active_tab());
                self.check(
                    self.app.tab_count() == tabs - 1
                        && self
                            .app
                            .tab_index_of_path(&self.dir.join("screen.asm"))
                            .is_none(),
                    "tab closed",
                );
                next(self);
            }
            4 if wait > 2 && !self.app.stale && !self.app.job_running() => {
                let n = bytes_of(&self.app, self.app.active_tab());
                self.check(
                    n == self.hello_bytes,
                    &format!(
                        "after closing the changed include tab, hello.asm is back to {n} bytes"
                    ),
                );
                self.shot(ctx, "15-tabs-after-close");
                next(self);
            }
            4 if wait > 300 => {
                self.check(false, "hello.asm re-assembled after the include tab closed");
                next(self);
            }
            5 if wait == 4 => {
                // With files open (and an unchanged Untitled tab in front),
                // drop a file on the window: it gets a tab of its own.
                self.app.new_tab();
                self.drop_before = self.app.tab_count();
                let dropped = self.dir.join("dropped.asm");
                fs::write(&dropped, "\tORG\t$5000\n\tNOP\n").unwrap();
                self.drop_file = Some(dropped);
            }
            5 if wait == 12 => {
                let dropped = self.dir.join("dropped.asm");
                let untitled_kept =
                    (0..self.app.tab_count()).any(|i| self.app.tab_name(i) == "Untitled");
                self.check(
                    self.app.tab_count() == self.drop_before + 1
                        && self.app.source_name() == "dropped.asm"
                        && self.app.tab_index_of_path(&dropped).is_some()
                        && untitled_kept,
                    &format!(
                        "dropped file opens in a new tab: {} -> {} tabs, front {}",
                        self.drop_before,
                        self.app.tab_count(),
                        self.app.source_name()
                    ),
                );
                self.shot(ctx, "16-dropped");
            }
            5 if wait == 18 => ctx.send_viewport_cmd(egui::ViewportCommand::Close),
            _ => {}
        }
    }

    fn step(&mut self, ctx: &egui::Context) {
        if self.tabs_phase > 0 {
            self.tabs_step(ctx);
            return;
        }
        let source_file = self.dir.join("selftest.asm");
        match self.frame {
            2 => {
                self.check(
                    self.app.lwasm_exe.is_some(),
                    &format!("lwasm.exe found: {}", self.app.lwasm_version),
                );
                if self.app.lwasm_exe.is_none() {
                    ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                }
            }
            3 => {
                fs::write(&source_file, BAD_SOURCE.replace('\n', "\r\n")).unwrap();
                let loaded = self.app.load_source_from(&source_file);
                self.check(loaded.is_ok(), "load source from disk");
                self.app.assemble_and_show();
                self.check(
                    self.app.error_count() == 1,
                    &format!("one error found: {:?}", self.app.diagnostics),
                );
                self.check(self.app.error_lines == vec![8], "error is on line 8");
                self.check(
                    self.app.diagnostics[0].message.contains("nowhere"),
                    "undefined symbol named",
                );
                self.check(self.app.tab == ResultTab::Problems, "Problems tab shown");
                self.check(!self.app.source.contains('\r'), "CRLF normalized on load");
                let jumped = self.app.jump_to_line(8);
                self.check(jumped, "jump to error line");
            }
            8 => self.shot(ctx, "1-errors"),
            12 => {
                self.app.source = self.app.source.replace("nowhere", "start");
                self.app.mark_edited(ctx.input(|i| i.time));
                self.check(
                    self.app.stale && self.app.dirty,
                    "edit marks stale and dirty",
                );
                self.app.assemble_and_show();
                self.check(self.app.error_count() == 0, "fixed program assembles");
                let summary = self.app.summary();
                self.check(
                    summary == "22 bytes, $1000-$1015, entry $1000",
                    &format!("summary: {summary}"),
                );
                let gutter = self.app.gutter_bytes(4);
                self.check(gutter == "1000 8603", &format!("gutter line 4: {gutter:?}"));
                self.check(
                    self.app.gutter_bytes(2) == "= 0003",
                    "EQU value in the gutter",
                );
                self.check(
                    self.app.gutter_cycles(4) == "2",
                    &format!("cycles line 4: {:?}", self.app.gutter_cycles(4)),
                );
                self.check(
                    self.app.listing.contains("Symbol Table:"),
                    "listing has the symbol table",
                );
                self.app.tab = ResultTab::Listing;
            }
            16 => self.shot(ctx, "2-listing"),
            20 => {
                self.check(
                    self.app.definition_line("loop@") == Some(5),
                    "loop@ defined on line 5",
                );
                self.app.tab = ResultTab::Symbols;
            }
            24 => self.shot(ctx, "3-symbols"),
            28 => {
                let cells = self.app.memory_cells();
                let first = cells.first().and_then(|(_, c)| c[0]);
                self.check(
                    first.is_some_and(|c| c.entry && c.line == 4),
                    "memory starts at the entry point from line 4",
                );
                self.app.tab = ResultTab::Memory;
                self.app.theme = "light".into();
                self.app.find.open = true;
                self.app.find.query = "MSG".into();
            }
            32 => self.shot(ctx, "4-memory-light"),
            36 => {
                self.check(self.app.find_next("MSG", 0).is_some(), "find ignores case");
                let saved = self.dir.join("saved.asm");
                let result = self.app.save_source_to(&saved);
                self.check(result.is_ok() && !self.app.dirty, "save source");
                let text = fs::read_to_string(&saved).unwrap_or_default();
                self.check(text.contains("\r\n"), "source saved with CRLF as read");
                self.app.set_format(Format::Srec);
                let s19 = self.dir.join("saved.s19");
                let result = self.app.export_to(&s19);
                let text = fs::read_to_string(&s19).unwrap_or_default();
                self.check(
                    result.is_ok() && text.contains("S1"),
                    &format!("export S-record: {result:?}"),
                );
                self.check(
                    self.dir.join("saved.lst").is_file(),
                    "export also wrote the listing",
                );
                self.check(
                    self.app.last_export_command.contains("--format=srec"),
                    "export command line shown",
                );
                self.app.source = self.app.source.replace("\tEND", "\tBOGUS\n\tEND");
                self.app.mark_edited(0.0);
                let refused = self.app.export_to(&s19);
                self.check(refused.is_err(), "export refused while errors exist");
                self.app.theme = "dark".into();
                self.app.find.open = false;
                self.app.set_format(Format::Decb);
                self.app.new_document();
                self.check(
                    !self.app.dirty && self.app.error_count() == 0,
                    &format!("new program template assembles: {:?}", self.app.diagnostics),
                );
            }
            40 => self.shot(ctx, "5-new-dark"),
            42 => self.app.show_keys = true,
            46 => self.shot(ctx, "6-keys"),
            50 => {
                self.app.show_keys = false;
                fs::write(self.dir.join("subs.asm"), "sub\tRTS\n\tLDA\tnope\n").unwrap();
                let main = self.dir.join("incmain.asm");
                fs::write(&main, INCLUDE_MAIN).unwrap();
                let loaded = self.app.load_source_from(&main);
                self.check(loaded.is_ok(), "load source with INCLUDE");
                let d = self.app.diagnostics.first().cloned();
                self.check(
                    d.as_ref().is_some_and(|d| {
                        d.file.as_deref() == Some("subs.asm") && d.editor_line == Some(3)
                    }),
                    &format!("include error lands on the INCLUDE line: {d:?}"),
                );
                fs::write(self.dir.join("subs.asm"), "sub\tRTS\n").unwrap();
                self.app.assemble_now();
                self.check(
                    self.app.error_count() == 0 && self.app.gutter_bytes(3) == "2003 39",
                    &format!("include bytes on line 3: {:?}", self.app.gutter_bytes(3)),
                );
            }
            54 => {
                self.app.source = MACRO_SOURCE.into();
                self.app.cpu = Cpu::M6809;
                self.app.mark_edited(0.0);
                self.app.assemble_now();
                self.check(
                    self.app.error_count() == 0,
                    &format!(
                        "PRAGMA 6309 in the source allows LDW: {:?}",
                        self.app.diagnostics
                    ),
                );
                self.check(
                    self.app.gutter_bytes(6).starts_with("3000 8E30"),
                    &format!(
                        "macro call line shows the expansion: {:?}",
                        self.app.gutter_bytes(6)
                    ),
                );
                let _ = self.app.jump_to_line(10);
            }
            58 => {
                let (cpu, line) = self.app.cpu_at_cursor();
                self.check(
                    cpu == Cpu::H6309 && line == Some(9),
                    "help bar CPU follows PRAGMA 6309",
                );
                self.shot(ctx, "7-macro-pragma");
            }
            62 => {
                self.app.source = "\tORG\t$100\n\tINX\n\tTAB\n".into();
                self.app.mark_edited(0.0);
                self.app.compat_6800 = false;
                self.app.assemble_now();
                let without = self.app.error_count();
                self.app.compat_6800 = true;
                self.app.invalidate();
                self.app.assemble_now();
                self.check(
                    without == 2 && self.app.error_count() == 0,
                    &format!(
                        "6800 compat box: {without} errors without, {} with",
                        self.app.error_count()
                    ),
                );
                self.app.compat_6800 = false;
                self.app.source = NEW_FILE_TEMPLATE.into();
                self.app.mark_edited(0.0);
                self.app.assemble_now();
                let _ = self.app.jump_to_line(5);
            }
            66 => {
                let info = self.app.current_line_info();
                self.check(
                    matches!(&info.help, LineHelp::Instruction(i) if i.name == "LDA")
                        && self.app.current_line_bytes() == Some(&[0xA6, 0x80][..]),
                    &format!("help bar shows LDA indexed on line {}", self.app.cursor.0),
                );
                self.shot(ctx, "8-help");
            }
            70 => {
                self.app.show_options = true;
            }
            74 => self.shot(ctx, "9-options"),
            78 => {
                self.app.show_options = false;
                let jumped = self.app.jump_to_line(7);
                self.check(jumped, "jump to line 7");
            }
            82 => {
                // Like a click in the side panel: the editor loses the focus.
                self.app.refocus_frames = 0;
                let id = self.app.editor_id();
                ctx.memory_mut(|m| m.surrender_focus(id));
            }
            86 => {
                self.check(
                    matches!(self.app.jump_mark, Some((7, Some(_)))),
                    &format!(
                        "line 7 stays marked without focus: {:?}",
                        self.app.jump_mark
                    ),
                );
                self.app.tab = ResultTab::Memory;
            }
            92 => {
                // Row 3F00 holds bytes of several lines; click the 5th byte
                // ($80, the postbyte of LDA ,X+ on line 5), not the row start.
                match self.app.memory_rows.iter().find(|(a, _)| *a == 0x3F00) {
                    Some((_, rect)) => {
                        let char_width = rect.width() / 39.0;
                        let pos = egui::pos2(
                            rect.min.x + (6.0 + 4.0 * 3.0 + 0.5) * char_width,
                            rect.center().y,
                        );
                        self.inject = vec![
                            egui::Event::PointerMoved(pos),
                            egui::Event::PointerButton {
                                pos,
                                button: egui::PointerButton::Primary,
                                pressed: true,
                                modifiers: egui::Modifiers::NONE,
                            },
                            egui::Event::PointerButton {
                                pos,
                                button: egui::PointerButton::Primary,
                                pressed: false,
                                modifiers: egui::Modifiers::NONE,
                            },
                        ];
                    }
                    None => self.check(false, "Memory row 3F00 drawn"),
                }
            }
            98 => {
                self.check(
                    matches!(self.app.jump_mark, Some((5, _))) && self.app.cursor.0 == 5,
                    &format!(
                        "clicking a byte goes to its own line (5): {:?}",
                        self.app.jump_mark
                    ),
                );
            }
            100 => self.shot(ctx, "10-memory-click"),
            104 => {
                self.app.tab = ResultTab::Output;
                // Assemble as you type runs lwasm in the background.
                self.bytes_before = self.app.placed.len();
                self.app.source = self.app.source.replace("\tEND", "\tNOP\n\tEND");
                self.app.mark_edited(0.0);
                self.app.auto_assemble = true;
            }
            106..=400 if self.done_at.is_none() => {
                if !self.app.stale && !self.app.job_running() {
                    self.check(
                        self.app.error_count() == 0
                            && self.app.placed.len() == self.bytes_before + 1,
                        &format!(
                            "assemble as you type finished in the background: {} bytes",
                            self.app.placed.len()
                        ),
                    );
                    self.shot(ctx, "11-lwasm-tab");
                    self.done_at = Some(self.frame);
                } else if self.frame == 400 {
                    self.check(false, "assemble as you type finished in the background");
                    self.done_at = Some(self.frame);
                }
            }
            f if self.done_at.is_some_and(|d| f == d + 4) => {
                // Hover over the gutter of an EQU line: the tooltip explains it.
                self.app.tab = ResultTab::Problems;
                self.app.source = BAD_SOURCE.replace("nowhere", "start");
                self.app.mark_edited(0.0);
                self.app.assemble_now();
                let tip = self.app.gutter_tooltip(2).unwrap_or_default();
                self.check(
                    tip.starts_with("COUNT = $0003 (3 decimal)"),
                    &format!("gutter tooltip for the EQU line: {tip:?}"),
                );
                let tip = self.app.gutter_tooltip(4).unwrap_or_default();
                self.check(
                    tip == "Address $1000: 2 bytes\n86 03\n2 clock cycles",
                    &format!("gutter tooltip for a code line: {tip:?}"),
                );
            }
            f if self.done_at.is_some_and(|d| f == d + 8) => match self.app.gutter_rows {
                Some((rect, row)) => {
                    let pos = egui::pos2(rect.left() + 30.0, rect.top() + row * 1.5);
                    self.inject = vec![egui::Event::PointerMoved(pos)];
                    self.hover_since = Some(ctx.input(|i| i.time));
                }
                None => self.check(false, "gutter drawn"),
            },
            _ if self
                .hover_since
                .is_some_and(|t| ctx.input(|i| i.time) > t + 1.2)
                && self.long_at.is_none() =>
            {
                self.shot(ctx, "12-gutter-tooltip");
                self.long_at = Some(self.frame + 4);
            }
            f if self.long_at == Some(f) => {
                // A long program, the editor scrolled to its end.
                let mut long = String::from("\tORG\t$4000\n");
                for i in 0..400 {
                    long.push_str(&format!("l{i}\tLDA\t#{}\n", i % 200));
                }
                self.app.source = long;
                self.app.mark_edited(0.0);
                self.app.assemble_now();
                self.inject = vec![egui::Event::PointerMoved(egui::pos2(5.0, 5.0))];
                let _ = self.app.jump_to_line(401);
            }
            f if self.long_at.is_some_and(|l| f == l + 50) => {
                self.check(
                    self.app.jump_mark_visible == Some(true),
                    "editor scrolled to line 401",
                );
                self.app.tab = ResultTab::Memory;
            }
            f if self.long_at.is_some_and(|l| f == l + 54) => {
                // Row $4008 cell +2 is $86 at $400A, the LDA opcode of line 7.
                // A hand click: press and release in different frames, with
                // the mouse moving a little in between.
                match self.app.memory_rows.iter().find(|(a, _)| *a == 0x4008) {
                    Some((_, rect)) => {
                        let w = rect.width() / 39.0;
                        let pos =
                            egui::pos2(rect.min.x + (6.0 + 2.0 * 3.0 + 0.5) * w, rect.center().y);
                        self.click_at = Some(pos);
                        self.inject = vec![
                            egui::Event::PointerMoved(pos),
                            egui::Event::PointerButton {
                                pos,
                                button: egui::PointerButton::Primary,
                                pressed: true,
                                modifiers: egui::Modifiers::NONE,
                            },
                        ];
                    }
                    None => self.check(false, "Memory row 4008 drawn"),
                }
            }
            f if self.long_at.is_some_and(|l| f == l + 57) => {
                if let Some(pos) = self.click_at {
                    let pos = pos + egui::vec2(3.0, 1.0);
                    self.inject = vec![
                        egui::Event::PointerMoved(pos),
                        egui::Event::PointerButton {
                            pos,
                            button: egui::PointerButton::Primary,
                            pressed: false,
                            modifiers: egui::Modifiers::NONE,
                        },
                    ];
                }
            }
            f if self.long_at.is_some_and(|l| f == l + 100) => {
                self.check(
                    matches!(self.app.jump_mark, Some((7, _)))
                        && self.app.jump_mark_visible == Some(true),
                    &format!(
                        "Memory click scrolls the editor to line 7: mark {:?}, visible {:?}",
                        self.app.jump_mark, self.app.jump_mark_visible
                    ),
                );
                self.shot(ctx, "13-memory-scroll");
                self.label_at = Some(f + 4);
            }
            f if self.label_at == Some(f) => {
                self.app.source = LABEL_SOURCE.to_owned();
                self.app.mark_edited(ctx.input(|i| i.time));
                self.app.place_cursor(5, 12); // end of "\tldq\t#1000"
            }
            f if self.label_at.is_some_and(|l| f == l + 10) => {
                let key = |pressed| egui::Event::Key {
                    key: egui::Key::Enter,
                    physical_key: None,
                    pressed,
                    repeat: false,
                    modifiers: egui::Modifiers::SHIFT,
                };
                self.inject = vec![key(true), key(false)];
            }
            f if self.label_at.is_some_and(|l| f == l + 16) => {
                self.check(
                    self.app.line_text(6).is_empty() && self.app.cursor == (6, 1),
                    &format!(
                        "Shift+Enter starts a label line: line 6 {:?}, cursor {:?}",
                        self.app.line_text(6),
                        self.app.cursor
                    ),
                );
                self.inject = vec![egui::Event::Text("next".into())];
            }
            f if self.label_at.is_some_and(|l| f == l + 22) => {
                let label = self.app.label_at(6);
                self.check(
                    self.app.line_text(6) == "next"
                        && label
                            .as_ref()
                            .is_some_and(|(n, _, uses)| n == "next" && *uses == [9]),
                    &format!("typed label at column 1: {label:?}"),
                );
                use lwasm_editor::lint::Hint;
                let hints: Vec<(usize, Hint)> = self
                    .app
                    .hints()
                    .iter()
                    .map(|h| (h.0, h.2.clone()))
                    .collect();
                self.check(
                    hints
                        == [
                            (8, Hint::IndentedLabel("begin".into())),
                            (
                                10,
                                Hint::CaseMismatch {
                                    used: "start".into(),
                                    defined: "Start".into(),
                                },
                            ),
                        ],
                    &format!("label hints: {hints:?}"),
                );
                self.app.place_cursor(10, 6);
            }
            f if self.label_at.is_some_and(|l| f == l + 30) => {
                self.shot(ctx, "14-label-hints");
                self.tabs_phase = 1;
            }
            f if self.closing_at == Some(f) => ctx.send_viewport_cmd(egui::ViewportCommand::Close),
            _ => {}
        }
    }
}

impl eframe::App for SelfTest {
    fn ui(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        self.frame += 1;
        self.step(&ctx);
        self.app.ui(ui, frame);
        ctx.request_repaint();
    }

    fn raw_input_hook(&mut self, _ctx: &egui::Context, raw_input: &mut egui::RawInput) {
        raw_input.events.append(&mut self.inject);
        // A real file drop, as Windows delivers it.
        if let Some(path) = self.drop_file.take() {
            raw_input
                .dropped_files
                .push(Arc::new(TestDrop(path)) as egui::DroppedFileHandle);
        }
    }

    fn clear_color(&self, visuals: &egui::Visuals) -> [f32; 4] {
        visuals.panel_fill.to_normalized_gamma_f32()
    }
}

fn run_self_test() -> eframe::Result {
    let dir = env::temp_dir().join(format!("lwasm-editor-selftest-{}", std::process::id()));
    fs::create_dir_all(&dir).map_err(|e| eframe::Error::AppCreation(Box::new(e)))?;
    let shots = env::var_os("LWED_SELFTEST_SHOTS").map(PathBuf::from);
    if let Some(shots) = &shots {
        let _ = fs::create_dir_all(shots);
    }
    let log = Arc::new(Mutex::new(vec![format!(
        "{APP_NAME} {} self-test",
        env!("CARGO_PKG_VERSION")
    )]));
    let mut app = EditorApp::for_test();
    app.format = Format::Decb;
    let test = SelfTest {
        app,
        frame: 0,
        dir: dir.clone(),
        shots,
        log: log.clone(),
        inject: Vec::new(),
        bytes_before: 0,
        done_at: None,
        hover_since: None,
        closing_at: None,
        long_at: None,
        click_at: None,
        tabs_phase: 0,
        tabs_wait: 0,
        hello_bytes: 0,
        drop_before: 0,
        drop_file: None,
        label_at: None,
    };
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title(format!("{APP_NAME} self-test"))
            .with_inner_size([1320.0, 820.0])
            .with_icon(icon()),
        persist_window: false,
        ..Default::default()
    };
    let result = eframe::run_native(
        "LWASM Editor self-test",
        options,
        Box::new(|_| Ok(Box::new(test))),
    );
    let _ = fs::remove_dir_all(&dir);

    let mut lines = log.lock().unwrap().clone();
    if !lines
        .iter()
        .any(|l| l.contains("dropped file opens in a new tab"))
    {
        SELF_TEST_OK.store(false, Ordering::SeqCst);
        lines.push("FAIL self-test did not reach the end".into());
    }
    let ok = SELF_TEST_OK.load(Ordering::SeqCst) && result.is_ok();
    lines.push(if ok {
        "LWASM Editor GUI self-test passed".into()
    } else {
        "LWASM Editor GUI self-test FAILED".into()
    });
    let text = lines.join("\n") + "\n";
    print!("{text}");
    if let Some(path) = env::var_os("LWED_SELFTEST_LOG") {
        let _ = fs::write(path, &text);
    }
    result?;
    if ok { Ok(()) } else { std::process::exit(1) }
}

// ----- screenshots for the User Guide --------------------------------------------

/// `lwasm-editor --doc-shots <sample.asm> <folder>`: opens the sample, goes
/// through the screens the User Guide shows and saves one PNG per screen.
/// docs\makeshots.bat runs it from a neutral folder.
struct DocShots {
    app: EditorApp,
    frame: u32,
    sample: PathBuf,
    out: PathBuf,
    original: String,
    inject: Vec<egui::Event>,
    log: Arc<Mutex<Vec<String>>>,
}

impl DocShots {
    fn shot(&self, ctx: &egui::Context, name: &str) {
        let path = self.out.join(format!("{name}.png"));
        let log = self.log.clone();
        ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(
            egui::ScreenshotCallback::new(move |image| {
                let [w, h] = image.size;
                let rgba: Vec<u8> = image.pixels.iter().flat_map(|c| c.to_array()).collect();
                let saved = image::RgbaImage::from_raw(w as u32, h as u32, rgba)
                    .is_some_and(|img| img.save(&path).is_ok());
                log.lock()
                    .unwrap()
                    .push(format!("{} saved={saved}", path.display()));
            }),
        ));
    }

    fn edit(&mut self, from: &str, to: &str) {
        self.app.source = self.original.replace(from, to);
        self.app.mark_edited(0.0);
        self.app.assemble_and_show();
    }

    fn pointer(&mut self, pos: egui::Pos2) {
        self.inject = vec![egui::Event::PointerMoved(pos)];
    }

    fn step(&mut self, ctx: &egui::Context) {
        match self.frame {
            3 => {
                if let Err(e) = self.app.load_source_from(&self.sample) {
                    self.log.lock().unwrap().push(format!("FAIL load: {e}"));
                    ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                    return;
                }
                self.original = self.app.source.clone();
                self.app.assemble_and_show();
                self.app.place_cursor(11, 9);
            }
            40 => self.shot(ctx, "main-window"),
            45 => {
                self.edit("BRA\tloop@", "BRA\tloop");
                self.app.place_cursor(14, 9);
            }
            80 => self.shot(ctx, "errors"),
            85 => {
                self.edit("", "");
                self.app.tab = ResultTab::Listing;
                self.app.place_cursor(9, 1);
            }
            100 => {
                if let Some((rect, row)) = self.app.gutter_rows {
                    self.pointer(egui::pos2(rect.left() + 60.0, rect.top() + row * 3.5));
                }
            }
            170 => self.shot(ctx, "gutter-tooltip"),
            175 => {
                self.pointer(egui::pos2(1150.0, 600.0));
                self.app.place_cursor(17, 9);
            }
            210 => self.shot(ctx, "help-directive"),
            215 => {
                self.app.place_cursor(13, 9);
            }
            250 => self.shot(ctx, "help-instruction"),
            290 => self.shot(ctx, "listing"),
            295 => self.app.tab = ResultTab::Symbols,
            330 => self.shot(ctx, "symbols"),
            335 => self.app.tab = ResultTab::Memory,
            370 => self.shot(ctx, "memory"),
            375 => {
                self.app.set_format(Format::Srec);
                let target = self.sample.with_extension("s19");
                if let Err(e) = self.app.export_to(&target) {
                    self.log.lock().unwrap().push(format!("FAIL export: {e}"));
                }
                self.app.tab = ResultTab::Output;
            }
            410 => self.shot(ctx, "lwasm-tab"),
            415 => self.app.show_options = true,
            450 => self.shot(ctx, "options"),
            455 => {
                self.app.show_options = false;
                self.app.show_keys = true;
            }
            490 => self.shot(ctx, "keys"),
            495 => {
                self.app.show_keys = false;
                self.app.tab = ResultTab::Problems;
                self.edit("\tORG\t$3F00\n", "\tORG\t$3F00\n\tPRAGMA\t6309\n");
                self.app.source = self
                    .app
                    .source
                    .replace("\tLDX\t#message", "\tLDW\t#0\t\t6309 only\n\tLDX\t#message");
                self.app.mark_edited(0.0);
                self.app.assemble_and_show();
                self.app.place_cursor(11, 9);
            }
            530 => self.shot(ctx, "cpu-6309"),
            535 => {
                self.edit("", "");
                self.app.set_format(Format::Decb);
                self.app.theme = "light".into();
                self.app.place_cursor(11, 9);
            }
            575 => self.shot(ctx, "light-theme"),
            585 => ctx.send_viewport_cmd(egui::ViewportCommand::Close),
            _ => {}
        }
    }
}

impl eframe::App for DocShots {
    fn ui(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        self.frame += 1;
        self.step(&ctx);
        self.app.ui(ui, frame);
        ctx.request_repaint();
    }

    fn raw_input_hook(&mut self, _ctx: &egui::Context, raw_input: &mut egui::RawInput) {
        raw_input.events.append(&mut self.inject);
    }

    fn clear_color(&self, visuals: &egui::Visuals) -> [f32; 4] {
        visuals.panel_fill.to_normalized_gamma_f32()
    }
}

fn run_doc_shots() -> eframe::Result {
    let args: Vec<String> = env::args().collect();
    let (Some(sample), Some(out)) = (args.get(2), args.get(3)) else {
        eprintln!("usage: lwasm-editor --doc-shots <sample.asm> <folder>");
        std::process::exit(2);
    };
    let out = PathBuf::from(out);
    let _ = fs::create_dir_all(&out);
    let log = Arc::new(Mutex::new(Vec::new()));
    let mut app = EditorApp::for_test();
    app.format = Format::Decb;
    app.theme = "dark".into();
    let shots = DocShots {
        app,
        frame: 0,
        sample: PathBuf::from(sample),
        out,
        original: String::new(),
        inject: Vec::new(),
        log: log.clone(),
    };
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title(APP_NAME)
            .with_inner_size([1200.0, 740.0])
            .with_icon(icon()),
        persist_window: false,
        ..Default::default()
    };
    let result = eframe::run_native(
        "LWASM Editor screenshots",
        options,
        Box::new(|_| Ok(Box::new(shots))),
    );
    let lines = log.lock().unwrap().clone();
    for line in &lines {
        println!("{line}");
    }
    result?;
    if lines
        .iter()
        .any(|l| l.starts_with("FAIL") || l.ends_with("saved=false"))
    {
        std::process::exit(1);
    }
    Ok(())
}
