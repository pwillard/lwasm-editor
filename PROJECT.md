# LWASM Editor - project notes

Editor front end for the existing `C:\Programs\lwtools\lwasm.exe` (LWTOOLS 4.24, manual `C:\Programs\lwtools\manual.pdf`). Modelled on the A68 editor (`D:\DEV\6800\a68-rust`). Unlike A68, nothing is reimplemented: lwasm.exe is the assembler, and the editor shows its results.

## Changes

- 0.2.1: User Guide Menus and Keys table lists View > Field guides (missing since 0.1.5). Documentation only.
- 0.2.0: branch `tabs-experiment` (0.2.0-alpha.1 to alpha.4) merged into main, accepted by the user. User Guide chapter `docs/chapters/tabs.adoc`, tab keys in the README and the Menus and Keys chapter. Guide screenshots still show the window before tabs (retake with `docs\makeshots.bat`).
- 0.2.0-alpha.4 (branch `tabs-experiment`): merged main 0.1.5 (field guides, label/case hints, Shift+Enter). Self-test order: memory, labels, then tabs.
- 0.2.0-alpha.3 (branch `tabs-experiment`): merged main 0.1.4 (missing-operand warning).
- 0.2.0-alpha.2 (branch `tabs-experiment`): with files open, a file opened or dropped always gets its own tab; an unchanged Untitled tab is reused only when it is the only tab (`active_is_pristine`). The self-test now drops a real file on the window (`TestDrop`, an `egui::DroppedFile`) while an Untitled tab is in front.
- 0.2.0-alpha.1 (branch `tabs-experiment`, not merged; the user decides after trying it): several files in tabs.
  - Design: the active tab stays in the old `EditorApp` fields; parked tabs are `tabs::Document`s and `swap_in` swaps the fields (macro `per_document!` lists them; a new per-file field must be added there). So every old method and the old self-test work unchanged.
  - User's rules: "assemble as you type" is on for one tab at most (`set_watched`). A tab whose file is INCLUDEd/USEd by another open tab cannot be assembled (`assemble_blocked`: Assemble, F7, Export, the checkbox are disabled with the reason); edits there re-run the outermost including file (`root_of`, `propagate_edit`) when that is the watched one.
  - Unsaved include tabs reach lwasm as `Job::overlays`, written beside the temporary main file. That needed the main file passed with `/` separators: the Windows lwasm finds a file's folder only by `/`; with `\` it searched the current folder instead of the including file's folder (contrary to the manual). With `/`, INCLUDE looks beside the main file, then the -I folders (source folder first); nested includes and INCLUDEBIN still resolve (tested).
  - Include detection (`include_graph`, cached by `content_rev`): INCLUDE/USE names, resolved like lwasm (including file's folder, then Options include folders), compared by `normalized` path. An INCLUDE inside IF/IFDEF counts too.
  - Include tabs show no gutter results; the results panel says which file assembles them; the status bar shows that file's state. A problem inside an open include tab jumps to that tab and line. Closing a changed include tab re-runs the file that included it.
  - New/Open open tabs (an untouched Untitled tab is reused; an open file is only switched to); Ctrl+W, middle-click, x close; Ctrl+Tab / Ctrl+Shift+Tab; closing or quitting asks once per changed tab; open tabs and the watched tab are restored next session (`Settings::open_tabs/active_tab/watched_tab`).
  - Not done on this branch: User Guide chapter, guide screenshots (chapter added in 0.2.0).
- 0.1.5: labels versus instructions. (1) Field guides: label column (col 1 to first tab stop) shaded with a line where instructions start (View > Field guides, `Settings::field_guides`). (2) `src/lint.rs`: orange underline anywhere in the file, message in the help bar, for an instruction/directive in column 1, an indented lone word that is no instruction/directive/source macro (lwasm "Bad opcode"), and a name differing from a label only by case (lwasm "Undefined symbol"; off under PRAGMA symbolnocase). Test `lint_hints_match_lwasm` checks these against lwasm (two sources: lwasm stops at Bad opcode before resolving names). (3) Help bar label row: name, value (current results only), lines using it. (4) Shift+Enter: new line in column 1 (`break_to_label_line`); self-test presses a real Shift+Enter and types a label. Also `text::fields`: an indented word ending in `:` is a label (lwasm accepts `  next:`), found while checking.
- 0.1.4: help bar warns in red when an instruction that needs an operand has none ("DIVQ needs an operand: #value, an address or indexed ..."), from the user's `divq` with no operand that lwasm reports as "Bad operand". `reference::needs_operand` / `operand_kinds`, `LineInfo::missing_operand`. Test `needs_operand_matches_lwasm` assembles every instruction bare with lwasm (6309, all instruction pragmas): the warned set equals the set lwasm rejects (6809-only HCF/RESET/RHF excluded; they fail for the CPU). Test that every table instruction and directive is found by name.
- 0.1.3 (found by the User Guide screenshots): (1) a jump centred the cursor horizontally too, scrolling the gutter out of view; now the scroll target spans from the left edge to the cursor. (2) The help-bar modes table drew under the results panel when the editor was narrow; it now sits in a horizontal ScrollArea and the left part is 36% clamped 220-360 px. (3) The gutter tooltip appeared below the whole gutter (one tall widget), far from the mouse in long files; now `on_hover_text_at_pointer`. Added `--doc-shots <sample> <folder>` (docs\makeshots.bat) and `EditorApp::place_cursor`.
- 0.1.2: Memory tab clicks were lost when the mouse moved a few pixels between press and release (the row Label was selectable, so egui started a text selection). Rows are now `selectable(false)`. The self-test clicks a byte with a 3 px move on a 401-line program scrolled to its end, waits for the scroll animation (up to ~0.3 s, so checks wait ~1 s, not a few frames) and checks the marked line is inside the editor's visible area (`jump_mark_visible`).
- 0.1.1: hover text on the gutter (`EditorApp::gutter_tooltip`): `= value` lines give the symbol and its full value (from the symbol table, since the listing shows only 16 bits); code lines give the address, all bytes and the cycles. The row is found from the pointer y / row height.

## Documentation

User Guide in `docs/` (AsciiDoctor, VTTX layout): `book.adoc` + `chapters/`, theme `resources/pdfstyles/screen-theme.yml` (Ubuntu fonts; Akkurat left out), `makeit.bat` builds `LWASM-Editor_UserGuide.pdf/.html` (generated, not in git). `makeshots.bat` makes the pictures: `--doc-shots` in a neutral folder `C:\LWASM-Guide` with TEMP pointed there (no user paths in the pictures), then `tools/crop_shots.py` (boxes for a 1200 x 740 window). Open items are marked `// TODO(author):` (license, Linux).

## Layout

- `src/lwasm.rs`: runs lwasm.exe.
  - Options and formats are turned into arguments.
  - The editor text is written as `lwed~src.asm` in a private temp folder. `~` cannot appear in a symbol or macro name, so listing tags ending in that name belong to the main file.
  - Arguments added to every run: `-I <source folder>` first, `--pragma=c` for cycle counts, `--list --symbols --tabs=0`.
  - lwasm runs with the source folder as its current folder, because INCLUDEBIN looks in the current folder.
  - `CREATE_NO_WINDOW`, and a 30 s timeout.
  - Reads `file(n) : ERROR : msg` messages from stderr, and `Warning (file:n): msg` from stdout after a successful run.
  - `resolve_lines` maps include-file messages to the INCLUDE line, and macro messages to the `name MACRO` line + n.
  - `decb_entry` reads the execution address from the DECB output.
- `src/listing.rs`: parses the listing. Each row has an address, up to 8 bytes (rows that only continue the bytes are joined), an EQU value, `(tag):line` and `[n]`/`(n)` cycles. Then the `Symbol Table:` section.
  - `line_records`: the bytes of INCLUDE files and macro expansions go on the calling line.
  - `placed_bytes`: drives the Memory tab. A row with a cycle count is an instruction; other bytes are data.
- `src/text.rs`: lwasm field rules (the operand ends at the first blank, inherent instructions treat the rest as a comment, FCC-style delimited strings, `'x` / `"xy` constants), Latin-1/CRLF decode and encode.
- `src/reference.rs` + generated `src/reference_data.rs` (273 mnemonics): help-bar data, directive and pragma tables, `cpu_at_line` (PRAGMA 6809/6309).
  - To regenerate: `py tools/probe_lwasm.py` (assembles every candidate mnemonic in 16 operand forms under 6809, 6309, and both with 6800compat/conv pragmas, and stores `tools/lwasm_forms.json`), then `py tools/gen_reference.py` (adds summaries and flags from `D:\DEV\6809\6x09_Instruction_Sets.pdf` via pdftotext, plus manual fixes in SUMMARY_FIX / FLAG_FIX).
- `src/gui/`: `mod.rs` holds the state and the dialog-free actions. `view.rs` draws the window. `highlight.rs` does the colours.
  - Assemble as you type runs on a worker thread, with a generation counter so a result for older text is thrown away.
  - F7, Export and the tests run lwasm synchronously.
- `src/bin/lwasm-editor.rs`: GUI main and `--self-test` (env vars `LWED_SELFTEST_SHOTS`, `LWED_SELFTEST_LOG`).

## lwasm behaviour found (4.24) that the editor relies on

- No listing, symbols or output are written when there are errors. On errors the gutter is empty and only the Problems tab is filled.
- First-pass errors stop lwasm before the second pass, so undefined symbols only show up after those are fixed. The Problems tab says so.
- The listing tag is the last 17 characters of the file name. Macro expansion rows are tagged with the macro name.
- END with an operand is accepted for every format (the manual says DECB only).
- `--format=hex` works although `--help` does not list it.
- `6800compat` adds ABA CBA CLC CLI CLV CPX DES DEX DEY INS INX INY SBA SEC SEI SEV TAB TAP TBA TPA TSX TXS WAI. It does not add LDAA or PSHA.
- Inherent instructions ignore the operand field (the rest of the line is a comment).

## Verified

- `cargo test`: 28 unit tests plus 8 tests in `tests/lwasm_run.rs`, which run the real exe. One of them checks the generated opcode table against lwasm: 270 forms.
- Clippy at 0 warnings.
- GUI `--self-test` passes on the debug and release builds, and I checked its 11 screenshots (dark and light themes).
- Real sources: disasm.asm (3011 bytes) and mc6839 quad.asm (604 bytes) from `D:\DEV\6809\SBC\6809-master\sbc`. The bytes placed in the editor equal lwasm's S-record data exactly.
- Several other files there (ExBasROM, assist09, wozmon, ...) fail under lwasm itself. They were written for as9/asm6809 (for example `FILL $FF, $DB00-*` with a blank inside the operand). That is the expected lwasm behaviour, not an editor bug.

## Not yet verified

- `build.bat` packaging run.
- Native file dialogs and the unsaved-changes question (by hand).
- OS-9 / obj formats on real projects.

## To do

- Linux version (under consideration). Points to change:
  - `lwasm::find_lwasm` looks for `lwasm.exe`; on Linux the name is `lwasm` and the default location would be `/usr/local/bin` (LWTOOLS `make install`) instead of `C:\Programs\lwtools`.
  - `CREATE_NO_WINDOW` is already behind `cfg(windows)`.
  - `build.rs` (winresource icon), `.cargo/config.toml` (crt-static, MSVC only), `build.bat` and `windows_subsystem` are Windows-only; a Linux build needs its own packaging (tar.gz or AppImage).
  - Paths in `--list`/`--output` and the temp folder are built with `Path`, so they should carry over; check INCLUDE paths with `/` and case-sensitive file names.
  - rfd file dialogs need GTK or xdg-desktop-portal on Linux.
  - Run the self-test and `tests/lwasm_run.rs` against a Linux lwasm build.
  - User Guide: add Linux install steps (see the TODO in `docs/chapters/intro.adoc`).

## Ideas

- Run the program in an emulator (XRoar / VCC / MAME) after export, as `68asm.cmd` does.
- Open INCLUDE files in tabs.
- lwlink projects.
