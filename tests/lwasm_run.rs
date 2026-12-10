//! Runs the real lwasm.exe (skipped with a note when it is not installed).

use std::fs;
use std::path::PathBuf;

use lwasm_editor::listing::{self, ByteRole};
use lwasm_editor::lwasm::{self, Cpu, Format, Job, Options, Severity};

fn exe() -> Option<PathBuf> {
    let found = lwasm::find_lwasm("");
    if found.is_none() {
        eprintln!("lwasm.exe not found: skipping");
    }
    found
}

fn job(exe: PathBuf, source: &str) -> Job {
    Job {
        exe,
        options: Options {
            cpu: Cpu::M6809,
            format: Format::Decb,
            ..Options::default()
        },
        source: source.to_owned(),
        latin1: false,
        source_path: None,
        output: None,
        listing_copy: None,
        map_file: None,
        symbol_dump: None,
        overlays: Vec::new(),
    }
}

fn temp_dir(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("lwed-test-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

const GOOD: &str = "DATA\tEQU\t$40\n\tORG\t$1000\nstart\tLDA\t#$12\n\tLDX\t#msg\nloop@\tLDB\t,X+\n\tBNE\tloop@\n\tRTS\tback\nmsg\tFCN\t/HI THERE/\n\tEND\tstart\n";

#[test]
fn good_source_gives_addresses_bytes_symbols_and_entry() {
    let Some(exe) = exe() else { return };
    let run = lwasm::run(&job(exe, GOOD));
    assert!(run.succeeded(), "{run:#?}");
    assert!(run.diagnostics.is_empty(), "{:?}", run.diagnostics);
    let recs = listing::line_records(&run.listing, 9, lwasm::is_main_tag);
    assert_eq!(recs[0].value, Some(0x40));
    assert_eq!(recs[2].address, Some(0x1000));
    assert_eq!(recs[2].bytes, vec![0x86, 0x12]);
    assert_eq!(
        recs[2].cycles.as_deref(),
        Some("2"),
        "6809 cycles from pragma c"
    );
    assert_eq!(recs[6].bytes, vec![0x39], "RTS: rest of line is a comment");
    assert_eq!(recs[7].bytes, b"HI THERE\0".to_vec());
    let names: Vec<&str> = run
        .listing
        .symbols
        .iter()
        .map(|s| s.name.as_str())
        .collect();
    assert!(
        names.contains(&"start") && names.contains(&"loop@"),
        "{names:?}"
    );
    assert_eq!(lwasm::decb_entry(&run.output), Some(0x1000));
    let placed = listing::placed_bytes(&run.listing, lwasm::is_main_tag);
    assert_eq!(placed[0], (0x1000, 0x86, 3, ByteRole::Opcode));
    assert!(
        placed
            .iter()
            .any(|p| p.0 == 0x100A && p.3 == ByteRole::Data)
    );
}

#[test]
fn errors_point_at_editor_lines() {
    let Some(exe) = exe() else { return };
    let src = GOOD.replace("\tRTS\tback", "\tLDW\t#1\n\tBADOP\t1");
    let run = lwasm::run(&job(exe.clone(), &src));
    assert!(!run.succeeded());
    let errors: Vec<_> = run.diagnostics.iter().filter(|d| d.is_error()).collect();
    assert_eq!(errors.len(), 2, "{:?}", run.diagnostics);
    assert_eq!(errors[0].editor_line, Some(7));
    assert!(errors[0].message.contains("6309"), "{}", errors[0].message);
    assert_eq!(errors[1].editor_line, Some(8));
    assert_eq!(errors[1].message, "Bad opcode");
    // The same source is fine as 6309 code apart from BADOP.
    let mut j = job(exe, &src);
    j.options.cpu = Cpu::H6309;
    let run = lwasm::run(&j);
    assert_eq!(run.error_count(), 1, "{:?}", run.diagnostics);
}

#[test]
fn includes_are_found_beside_the_saved_source() {
    let Some(exe) = exe() else { return };
    let dir = temp_dir("inc");
    fs::write(dir.join("sub.asm"), "sub\tRTS\n\tLDA\tnope\n").unwrap();
    let src = "\tORG\t$2000\n\tJSR\tsub\n\tINCLUDE\tsub.asm\n\tEND\n";
    let mut j = job(exe.clone(), src);
    j.source_path = Some(dir.join("main.asm"));
    let run = lwasm::run(&j);
    let d = &run.diagnostics[0];
    assert_eq!(d.file.as_deref(), Some("sub.asm"), "{:?}", run.diagnostics);
    assert_eq!((d.line, d.editor_line), (Some(2), Some(3)));
    fs::write(dir.join("sub.asm"), "sub\tRTS\n").unwrap();
    let run = lwasm::run(&j);
    assert!(run.succeeded(), "{:?}", run.diagnostics);
    let recs = listing::line_records(&run.listing, 4, lwasm::is_main_tag);
    assert_eq!(
        recs[2].bytes,
        vec![0x39],
        "include bytes on the INCLUDE line"
    );
    assert!(recs[2].expanded);
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn export_writes_the_real_files() {
    let Some(exe) = exe() else { return };
    let dir = temp_dir("export");
    let mut j = job(exe, GOOD);
    j.options.format = Format::Srec;
    j.output = Some(dir.join("prog.s19"));
    j.listing_copy = Some(dir.join("prog.lst"));
    j.map_file = Some(dir.join("prog.map"));
    let run = lwasm::run(&j);
    assert!(run.succeeded(), "{run:#?}");
    let s19 = fs::read_to_string(dir.join("prog.s19")).unwrap();
    assert!(s19.contains("S1"), "{s19}");
    let lst = fs::read_to_string(dir.join("prog.lst")).unwrap();
    assert!(lst.contains("Symbol Table:"));
    assert!(
        fs::read_to_string(dir.join("prog.map"))
            .unwrap()
            .contains("start")
    );
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn warnings_on_success_and_6800_compat() {
    let Some(exe) = exe() else { return };
    let src = "\tORG\t$100\n\tWARNING\tcareful\n\tINX\n\tTAB\n";
    let run = lwasm::run(&job(exe.clone(), src));
    assert!(!run.succeeded(), "INX/TAB need 6800compat");
    let mut j = job(exe, src);
    j.options.pragmas = vec!["6800compat".into()];
    let run = lwasm::run(&j);
    assert!(run.succeeded(), "{:?}", run.diagnostics);
    assert_eq!(run.diagnostics.len(), 1);
    assert_eq!(run.diagnostics[0].severity, Severity::Warning);
    assert_eq!(run.diagnostics[0].editor_line, Some(2));
}

#[test]
fn latin1_text_keeps_its_bytes() {
    let Some(exe) = exe() else { return };
    let mut j = job(exe, "\tORG\t0\n\tFCC\t/\u{e9}/\n");
    j.latin1 = true;
    j.options.format = Format::Raw;
    let run = lwasm::run(&j);
    assert!(run.succeeded(), "{:?}", run.diagnostics);
    assert_eq!(run.output, vec![0xE9]);
}

#[test]
fn missing_exe_is_reported() {
    let run = lwasm::run(&job(PathBuf::from(r"C:\nowhere\lwasm.exe"), GOOD));
    assert!(run.failure.as_deref().unwrap().contains("not found"));
    assert_eq!(run.error_count(), 1);
}

#[test]
fn every_measured_form_still_assembles_the_same() {
    // The help bar's opcode table was measured with lwasm; check a sample of
    // forms against this lwasm so a different version shows up here.
    let Some(exe) = exe() else { return };
    use lwasm_editor::reference::{INSTRUCTIONS, Mode};
    let mut src = String::from("\topt\t6800compat,6809conv\n");
    let mut expect = Vec::new();
    for ins in INSTRUCTIONS
        .iter()
        .filter(|i| i.on_6809 != lwasm_editor::reference::Avail::No)
    {
        for form in ins.forms {
            let operand = match form.mode {
                Mode::Inherent => "",
                Mode::Immediate => "#1",
                Mode::Direct => "<$10",
                Mode::Extended => ">$1234",
                Mode::Indexed => ",X",
                _ => continue,
            };
            src.push_str(&format!("\t{}\t{operand}\n", ins.name));
            expect.push((ins.name, form.opcode_6809));
        }
    }
    let run = lwasm::run(&job(exe, &src));
    assert!(run.succeeded(), "{:?}", run.diagnostics);
    let recs = listing::line_records(&run.listing, expect.len() + 1, lwasm::is_main_tag);
    for (i, (name, opcode)) in expect.iter().enumerate() {
        let hex: String = recs[i + 1]
            .bytes
            .iter()
            .map(|b| format!("{b:02X}"))
            .collect();
        assert!(hex.starts_with(opcode), "{name}: {hex} vs {opcode}");
    }
    assert!(expect.len() > 250, "{}", expect.len());
}

/// The help bar's "needs an operand" warning agrees with lwasm for every
/// instruction (6309 with all instruction pragmas on, so all are known).
#[test]
fn needs_operand_matches_lwasm() {
    use lwasm_editor::reference::{Avail, INSTRUCTIONS, needs_operand};
    let Some(exe) = exe() else { return };
    let mut source = String::from("\tORG\t$1000\n");
    for i in INSTRUCTIONS {
        source.push('\t');
        source.push_str(i.name);
        source.push('\n');
    }
    let mut job = job(exe, &source);
    job.options.cpu = Cpu::H6309;
    job.options.pragmas = vec!["6800compat".into(), "6809conv".into(), "6309conv".into()];
    let run = lwasm::run(&job);
    let rejected: std::collections::BTreeSet<&str> = run
        .diagnostics
        .iter()
        .filter(|d| d.is_error())
        .filter_map(|d| d.line)
        .filter_map(|line| INSTRUCTIONS.get(line.checked_sub(2)?))
        // 6809-only ones (HCF, RESET, RHF) fail for that reason.
        .filter(|i| i.on_6309 != Avail::No)
        .map(|i| i.name)
        .collect();
    let flagged: std::collections::BTreeSet<&str> = INSTRUCTIONS
        .iter()
        .filter(|i| needs_operand(i) && i.on_6309 != Avail::No)
        .map(|i| i.name)
        .collect();
    let missed: Vec<_> = rejected.difference(&flagged).collect();
    let wrong: Vec<_> = flagged.difference(&rejected).collect();
    assert!(
        missed.is_empty() && wrong.is_empty(),
        "lwasm rejects but no warning: {missed:?}; warning but lwasm accepts: {wrong:?}"
    );
    assert!(
        flagged.contains("DIVQ") && flagged.len() > 150,
        "{}",
        flagged.len()
    );
}

/// The editor's label/name hints agree with lwasm: an indented lone word is
/// "Bad opcode", a name differing only in case is "Undefined symbol", and
/// the things not flagged (indented `label:`, macro calls) assemble. lwasm
/// stops at a bad opcode before resolving names, so two sources.
#[test]
fn lint_hints_match_lwasm() {
    use lwasm_editor::lint::{Hint, source_hints};
    let Some(exe) = exe() else { return };
    let body = "\tORG\t$1000\nStart\tNOP\nshow\tMACRO\n\tNOP\n\tENDM\n\tSHOW\n\tshow\n  done:\tNOP\n  next:\n\tBRA\tnext\n\tLDX\t#START\n\tFCC\t/start/\n\tEND\tstart\n";
    let with_bad_opcode = body.replacen("Start\tNOP\n", "Start\tNOP\n  begin\n", 1);
    for (source, want) in [
        (
            body.to_owned(),
            vec![(11, "Undefined symbol"), (13, "Undefined symbol")],
        ),
        (with_bad_opcode, vec![(3, "Bad opcode")]),
    ] {
        let mut hinted: Vec<(usize, &str)> = source_hints(&source)
            .iter()
            .map(|(line, _, hint)| {
                (
                    *line,
                    match hint {
                        Hint::IndentedLabel(_) => "Bad opcode",
                        Hint::CaseMismatch { .. } => "Undefined symbol",
                        Hint::KeywordInColumn1(_) => "none",
                    },
                )
            })
            .collect();
        hinted.sort();
        let run = lwasm::run(&job(exe.clone(), &source));
        let errors: Vec<(usize, String)> = run
            .diagnostics
            .iter()
            .filter(|d| d.is_error())
            .filter_map(|d| Some((d.line?, d.message.clone())))
            .collect();
        if want.len() == 1 {
            // Only the bad opcode counts here; names are not resolved.
            hinted.retain(|h| h.1 == "Bad opcode");
        }
        assert_eq!(hinted, want);
        for (line, text) in &want {
            assert!(
                errors.iter().any(|(l, m)| l == line && m.contains(text)),
                "line {line}: lwasm said {errors:?}"
            );
        }
        assert_eq!(
            errors.len(),
            want.len(),
            "lwasm errors not hinted: {errors:?}"
        );
    }
}
