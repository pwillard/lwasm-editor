# LWASM Editor

A Windows editor for 6809 and 6309 assembly language. It uses `lwasm.exe` from LWTOOLS to do the assembling, and shows the results next to your source as you type.

Version 0.2.1: several files in tabs (since 0.2.0).

## What you need

- `lwasm.exe` from LWTOOLS (http://lwtools.ca). The editor finds it by itself in `C:\Programs\lwtools`, next to `lwasm-editor.exe`, or on the PATH. If it is somewhere else, choose it in Build > lwasm options > Browse.
- Windows 10 or 11. `lwasm-editor.exe` is a single program file and needs no installation.

The editor does not change or include lwasm. It runs lwasm.exe as a separate program, exactly as you would from a command prompt.

## Using it

- Type a program, or open one (File > Open, or drop a file on the window). Files ending in `.asm`, `.s`, `.a09`, `.src`, `.6809` and `.txt` are offered.
- The program is checked with lwasm shortly after you stop typing (or press F7).
- The column beside the source shows each line's line number, address, bytes and clock cycles, all taken from lwasm's own listing. A line that defines a value (EQU, SET, `=`) shows `= value` instead, because it puts no bytes in memory (`= 0040`). Hover over the column for the details of a line: the symbol and its full value in hex and decimal, or the address, every byte and the clock cycles (since 0.1.1).
- Errors are underlined in red and warnings in amber. The Problems tab lists them; click one to go to its line, or press F8 for the next one.
  - An error inside an INCLUDE file is shown on the INCLUDE line.
  - An error inside a macro is shown in the macro's definition.
  - lwasm stops after errors in its first pass, so fixing those can show more errors (for example undefined symbols).
- Tabs on the right:
  - **Listing:** lwasm's listing.
  - **Symbols:** every label with its value. Click a name to go to it.
  - **Memory:** the bytes in memory order, coloured as opcode, operand or data. Click a byte to go to the line that made it: the editor scrolls there and marks the line.
  - **lwasm:** the exact command that was run and everything lwasm printed.
- The help bar under the editor explains the line the cursor is on:
  - For an instruction: what it does, which flags it changes, and every addressing mode with opcode, size and clock cycles for the 6809 and the 6309. The mode this line uses is marked.
  - For a directive or PRAGMA line: what it does, with an example.
  - Otherwise: how a line is laid out.

## Several files in tabs (since 0.2.0)

- Every file you open, drop or start with New gets its own tab. A file that is already open is only brought to the front.
- Assemble as you type is on for one tab at a time.
- A tab whose file is INCLUDEd (or USEd) by another open tab is assembled through that file: Assemble, F7 and Export are off there, and edits re-run the including file, unsaved text included.
- Closing or quitting asks once per changed tab. Open tabs come back next time.

## Toolbar

- **CPU:** 6809 or 6309 (lwasm `--6809` / `--6309`). A `PRAGMA 6809` or `PRAGMA 6309` line in the source changes the CPU from that line on. The toolbar points that line out, and the help bar and status bar follow it.
- **6800 compat:** accepts 6800 instructions such as INX, TAB, CBA and CLC, assembled as 6809 code (lwasm `--6800compat`).
- **Output:** the file format for Export:
  - DECB (CoCo LOADM)
  - raw binary
  - Motorola S-record
  - Intel HEX
  - ASCII hex
  - Color BASIC loader
  - LWLINK object file
  - OS-9 module
  - Dragon DOS
  - absolute binary
- **Export... (Ctrl+E):** lwasm writes the output file. By default it also writes the listing (`.lst`) beside it. Export is refused while there are errors. The lwasm tab then shows a command line you can use to do the same export by hand.
- **Options...:**
  - Where lwasm.exe is.
  - Pragmas (with check boxes for the common ones).
  - Defines (`DEBUG, RAMTOP=$7FFF`).
  - Extra include folders.
  - Other lwasm options.
  - Whether Export also writes a `.map` and a `.sym` file.

## How lines are read (lwasm rules)

- A label starts in column 1. Start a line with a Tab or space if it has no label.
- The operand ends at the first blank. The rest of the line is a comment, so no `;` is needed.
- Lines starting with `*` or `;` are comments.
- Local labels contain `@` or `?` (for example `loop@`). They end at a blank line.

## Keys

| Key | Action |
|---|---|
| F7 | Assemble now |
| F8 | Next problem |
| Ctrl+E | Export |
| Ctrl+N / Ctrl+O | New / Open (each in its own tab) |
| Ctrl+Tab / Ctrl+Shift+Tab | Next / previous tab |
| Ctrl+W | Close the tab (or middle-click it) |
| Ctrl+S / Ctrl+Shift+S | Save / Save as |
| Ctrl+F, F3 | Find, find next |
| Ctrl+G | Go to line |
| Ctrl+ + / - / 0 | Text larger / smaller / reset |

## Other details

- Tabs line up at 8-column stops, like lwasm listings.
- Pressing Enter starts the new line at the instruction column.
- Files are saved with the same line ends and character set they had when opened. Old Latin-1 files keep their exact bytes. New files use CRLF.
- Settings and recent files are remembered between runs.

## Planned (to do)

- A Linux version is being considered. LWTOOLS builds on Linux and the editor's GUI library (egui) is cross-platform; see PROJECT.md for what would need changing.

## Credits

- **lwasm and LWTOOLS:** William Astle (GPL-3.0). This editor runs lwasm.exe as a separate program and does not include it.
- **Instruction summaries and flag effects:** taken from Darren Atkinson, "Motorola 6809 and Hitachi 6309 Programmers Reference" (2009).
- **Opcodes, sizes and clock cycles:** measured with lwasm itself (`tools/probe_lwasm.py`, `tools/gen_reference.py`).

## User Guide

`docs\LWASM-Editor_UserGuide.pdf` (and `.html`), built from the AsciiDoctor source `docs\book.adoc` + `docs\chapters\` with `docs\makeit.bat`. The pictures come from `docs\makeshots.bat`, which runs `lwasm-editor --doc-shots` on `docs\examples\hello.asm` and crops the screenshots (`docs\tools\crop_shots.py`, needs Python with Pillow). Retake them after a change to the window.

## Build and test

```text
cargo test                      (the lwasm tests are skipped if lwasm.exe is missing)
cargo clippy --all-targets -- -D warnings
cargo run --release -- --self-test
build.bat                       (tests, release build, self-test, release\LWASM-Editor-<ver>.zip)
```

The self-test opens the real window, works through the main tasks with lwasm and closes the window again.
- Set `LWED_SELFTEST_SHOTS=<folder>` to save a screenshot of each stage.
- Set `LWED_SELFTEST_LOG=<file>` to save the check log.
