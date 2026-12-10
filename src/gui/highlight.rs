//! Syntax highlighting for lwasm source lines.
//!
//! `spans(line)` splits one line into coloured pieces that cover the whole
//! line without gaps, using the same field rules as lwasm (see
//! `crate::text::fields`): the comment after the operand needs no `;`.

use std::ops::Range;

use eframe::egui::{self, Color32, FontId, TextFormat, text::LayoutJob};

use crate::text::{self, LineKind};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Plain,
    Comment,
    Label,
    Mnemonic,
    Directive,
    /// Unknown opcode: a macro call (or a typo).
    Macro,
    Number,
    Str,
    Register,
    Punct,
}

const REGISTERS: &[&str] = &[
    "A", "B", "CC", "D", "DP", "E", "F", "MD", "PC", "PCR", "Q", "S", "U", "V", "W", "X", "Y",
];

fn is_register(word: &str) -> bool {
    REGISTERS
        .binary_search(&word.to_ascii_uppercase().as_str())
        .is_ok()
}

fn opcode_kind(op: &str) -> Kind {
    if crate::reference::instruction(op).is_some() {
        Kind::Mnemonic
    } else if crate::reference::directive(op).is_some() {
        Kind::Directive
    } else {
        Kind::Macro
    }
}

fn is_word_char(c: char) -> bool {
    c.is_alphanumeric() || matches!(c, '_' | '.' | '$' | '@' | '?')
}

fn word_end(s: &str, from: usize) -> usize {
    s[from..]
        .char_indices()
        .find(|(_, c)| !is_word_char(*c))
        .map_or(s.len(), |(i, _)| from + i)
}

fn next_char(s: &str, from: usize) -> usize {
    s[from..]
        .chars()
        .next()
        .map_or(s.len(), |c| from + c.len_utf8())
}

/// Colour pieces of an operand (`range` of `line`).
fn operand_spans(line: &str, range: Range<usize>, op: &str, out: &mut Vec<(Kind, Range<usize>)>) {
    let instruction = crate::reference::instruction(op).is_some();
    if text::is_string_directive(op) || text::is_message_directive(op) {
        // FCC /text/,13 : the delimited part is a string.
        let operand = &line[range.clone()];
        if text::is_message_directive(op) {
            out.push((Kind::Str, range));
            return;
        }
        let mut it = operand.char_indices();
        if let Some((_, delim)) = it.next() {
            let close = it
                .find(|(_, c)| *c == delim)
                .map_or(operand.len(), |(i, c)| i + c.len_utf8());
            out.push((Kind::Str, range.start..range.start + close));
            let rest = range.start + close..range.end;
            if !rest.is_empty() {
                generic_operand(line, rest, false, out);
            }
        }
        return;
    }
    generic_operand(line, range, instruction, out);
}

fn generic_operand(
    line: &str,
    range: Range<usize>,
    registers: bool,
    out: &mut Vec<(Kind, Range<usize>)>,
) {
    let code = &line[..range.end];
    let bytes = code.as_bytes();
    let mut pos = range.start;
    while pos < range.end {
        let c = bytes[pos];
        let (kind, end) = match c {
            b'\'' => (Kind::Str, next_char(code, next_char(code, pos))),
            b'"' => {
                // "xy two-character constant, or a quoted name.
                let close = code[pos + 1..].find('"').map(|i| pos + 1 + i + 1);
                let two = next_char(code, next_char(code, next_char(code, pos)));
                (Kind::Str, close.unwrap_or(two).min(range.end))
            }
            b'$' | b'%' | b'@' | b'&'
                if pos + 1 < range.end && bytes[pos + 1].is_ascii_alphanumeric() =>
            {
                let end = word_end(code, pos + 1);
                let digits = &code[pos + 1..end];
                let number = match c {
                    b'$' => digits.bytes().all(|b| b.is_ascii_hexdigit()),
                    b'%' => digits.bytes().all(|b| b == b'0' || b == b'1'),
                    _ => digits.bytes().all(|b| b.is_ascii_digit()),
                };
                if number {
                    (Kind::Number, end)
                } else if c == b'%' || c == b'&' {
                    (Kind::Punct, pos + 1)
                } else {
                    (Kind::Plain, end)
                }
            }
            b'0'..=b'9' => (Kind::Number, word_end(code, pos)),
            _ if (c as char).is_alphabetic()
                || c == b'_'
                || c == b'.'
                || c == b'?'
                || c == b'@' =>
            {
                let end = word_end(code, pos);
                let kind = if registers && is_register(&code[pos..end]) {
                    Kind::Register
                } else {
                    Kind::Plain
                };
                (kind, end)
            }
            _ if c.is_ascii() => (Kind::Punct, pos + 1),
            _ => (Kind::Plain, next_char(code, pos)),
        };
        let end = end.min(range.end).max(pos + 1);
        out.push((kind, pos..end));
        pos = end;
    }
}

pub fn spans(line: &str) -> Vec<(Kind, Range<usize>)> {
    let mut pieces: Vec<(Kind, Range<usize>)> = Vec::new();
    let f = text::fields(line);
    if f.kind == LineKind::Comment {
        pieces.push((Kind::Comment, 0..line.len()));
    } else if f.kind == LineKind::Code {
        if let Some(r) = f.label.clone() {
            pieces.push((Kind::Label, r));
        }
        if let Some(r) = f.opcode.clone() {
            pieces.push((opcode_kind(&line[r.clone()]), r));
        }
        if let (Some(r), Some(op)) = (f.operand.clone(), f.opcode(line)) {
            operand_spans(line, r, op, &mut pieces);
        }
        if let Some(r) = f.comment.clone() {
            pieces.push((Kind::Comment, r.start..line.len()));
        }
    }
    // Fill the gaps (blanks) and merge neighbours of the same kind.
    let mut out: Vec<(Kind, Range<usize>)> = Vec::new();
    let mut push = |kind: Kind, range: Range<usize>| {
        if range.is_empty() {
            return;
        }
        if let Some(last) = out.last_mut()
            && last.0 == kind
            && last.1.end == range.start
        {
            last.1.end = range.end;
            return;
        }
        out.push((kind, range));
    };
    let mut pos = 0;
    for (kind, range) in pieces {
        if range.start < pos {
            continue;
        }
        push(Kind::Plain, pos..range.start);
        pos = range.end;
        push(kind, range);
    }
    push(Kind::Plain, pos..line.len());
    out
}

pub fn color(kind: Kind, dark: bool) -> Color32 {
    match (kind, dark) {
        (Kind::Plain, true) => Color32::from_rgb(212, 212, 212),
        (Kind::Plain, false) => Color32::from_rgb(30, 30, 30),
        (Kind::Comment, true) => Color32::from_rgb(106, 153, 85),
        (Kind::Comment, false) => Color32::from_rgb(0, 128, 0),
        (Kind::Label, true) => Color32::from_rgb(220, 220, 170),
        (Kind::Label, false) => Color32::from_rgb(121, 94, 38),
        (Kind::Mnemonic, true) => Color32::from_rgb(86, 156, 214),
        (Kind::Mnemonic, false) => Color32::from_rgb(0, 0, 255),
        (Kind::Directive, true) => Color32::from_rgb(197, 134, 192),
        (Kind::Directive, false) => Color32::from_rgb(175, 0, 219),
        (Kind::Macro, true) => Color32::from_rgb(78, 201, 176),
        (Kind::Macro, false) => Color32::from_rgb(38, 127, 153),
        (Kind::Number, true) => Color32::from_rgb(181, 206, 168),
        (Kind::Number, false) => Color32::from_rgb(9, 134, 88),
        (Kind::Str, true) => Color32::from_rgb(206, 145, 120),
        (Kind::Str, false) => Color32::from_rgb(163, 21, 21),
        (Kind::Register, true) => Color32::from_rgb(156, 220, 254),
        (Kind::Register, false) => Color32::from_rgb(0, 112, 193),
        (Kind::Punct, true) => Color32::from_rgb(160, 160, 160),
        (Kind::Punct, false) => Color32::from_rgb(90, 90, 90),
    }
}

/// Tab stops every 8 columns, as lwasm listings assume (--tabs=8).
pub const TAB_STOP: usize = 8;

/// Widths needed to draw tabs at real tab stops. egui draws a tab as a
/// fixed-width glyph, so the section after each tab is shifted by
/// `leading_space` to land on the next stop.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TabWidths {
    pub space: f32,
    /// Width egui gives the tab glyph itself.
    pub tab_glyph: f32,
}

/// Underline for words with a lint hint.
pub fn hint_stroke(dark: bool) -> egui::Stroke {
    egui::Stroke::new(
        2.0,
        if dark {
            Color32::from_rgb(255, 140, 60)
        } else {
            Color32::from_rgb(220, 90, 0)
        },
    )
}

/// Highlight a whole buffer. Lines in `error_lines` are underlined red,
/// lines in `warning_lines` amber; `marks` (1-based line, byte range) are
/// words with a lint hint, underlined orange.
pub fn layout_job(
    text: &str,
    font: FontId,
    dark: bool,
    error_lines: &[usize],
    warning_lines: &[usize],
    marks: &[(usize, Range<usize>)],
    tabs: Option<TabWidths>,
) -> LayoutJob {
    let mut job = LayoutJob::default();
    let red = egui::Stroke::new(1.5, Color32::from_rgb(240, 80, 80));
    let amber = egui::Stroke::new(1.5, Color32::from_rgb(230, 170, 40));
    let mut offset = 0;
    for (index, line) in text.split('\n').enumerate() {
        let underline = if error_lines.binary_search(&(index + 1)).is_ok() {
            red
        } else if warning_lines.binary_search(&(index + 1)).is_ok() {
            amber
        } else {
            egui::Stroke::NONE
        };
        let line_marks: Vec<&Range<usize>> = marks
            .iter()
            .filter(|(l, _)| *l == index + 1)
            .map(|(_, r)| r)
            .collect();
        let mut column = 0;
        let mut lead = 0.0;
        // Spans, cut where a marked word starts or ends.
        let mut pieces: Vec<(Kind, Range<usize>, bool)> = Vec::new();
        for (kind, range) in spans(line) {
            let mut cuts: Vec<usize> = line_marks
                .iter()
                .flat_map(|m| [m.start, m.end])
                .filter(|&c| c > range.start && c < range.end)
                .collect();
            cuts.sort_unstable();
            let mut start = range.start;
            for end in cuts.into_iter().chain([range.end]) {
                if end > start {
                    let marked = line_marks.iter().any(|m| m.start <= start && end <= m.end);
                    pieces.push((kind, start..end, marked));
                    start = end;
                }
            }
        }
        for (kind, range, marked) in pieces {
            let format = TextFormat {
                font_id: font.clone(),
                color: color(kind, dark),
                underline: if marked { hint_stroke(dark) } else { underline },
                ..Default::default()
            };
            for piece in line[range].split_inclusive('\t') {
                let (body, tab) = match piece.strip_suffix('\t') {
                    Some(body) => (body, true),
                    None => (piece, false),
                };
                if !body.is_empty() {
                    job.append(body, std::mem::take(&mut lead), format.clone());
                    column += body.chars().count();
                }
                if tab {
                    job.append("\t", std::mem::take(&mut lead), format.clone());
                    let next = (column / TAB_STOP + 1) * TAB_STOP;
                    if let Some(w) = tabs {
                        lead = (next - column) as f32 * w.space - w.tab_glyph;
                    }
                    column = next;
                }
            }
        }
        offset += line.len();
        if offset < text.len() {
            job.append(
                "\n",
                0.0,
                TextFormat {
                    font_id: font.clone(),
                    ..Default::default()
                },
            );
            offset += 1;
        }
    }
    job.wrap.max_width = f32::INFINITY;
    job
}

#[cfg(test)]
mod tests {
    use super::*;

    fn kinds(line: &str) -> Vec<(Kind, &str)> {
        spans(line)
            .into_iter()
            .map(|(k, r)| (k, &line[r]))
            .collect()
    }

    fn covers(line: &str) {
        let mut pos = 0;
        for (_, r) in spans(line) {
            assert_eq!(r.start, pos, "gap in {line:?}");
            pos = r.end;
        }
        assert_eq!(pos, line.len(), "not covered: {line:?}");
    }

    #[test]
    fn register_list_is_sorted() {
        let mut sorted = REGISTERS.to_vec();
        sorted.sort_unstable();
        assert_eq!(sorted, REGISTERS);
    }

    #[test]
    fn whole_line_is_covered() {
        for line in [
            "",
            "   ",
            "* star comment",
            "start\tLDA\t#$12\tload",
            "\tFCC\t/A;B C/,13\tmsg",
            "loop@\tLDA\t[5,X]",
            "\tFCB\t%1010,@17,12,&9",
            "é\tNOP\tünïcode",
            "\tLDD\t#\"AB",
            "\tLDA\t#'",
            "\tERROR\tthis is bad",
            "*PRAGMA nolist",
        ] {
            covers(line);
        }
    }

    #[test]
    fn fields_are_classified() {
        let k = kinds("start\tLDA\t#$12,X\tload it");
        assert_eq!(k[0], (Kind::Label, "start"));
        assert!(k.contains(&(Kind::Mnemonic, "LDA")));
        assert!(k.contains(&(Kind::Number, "$12")));
        assert!(k.contains(&(Kind::Register, "X")));
        assert_eq!(k.last().unwrap(), &(Kind::Comment, "load it"));
        let k = kinds("\tRTS\tback to caller");
        assert_eq!(k.last().unwrap(), &(Kind::Comment, "back to caller"));
    }

    #[test]
    fn directives_strings_macros() {
        let k = kinds("msg\tfcc\t/HI THERE/\tgreeting");
        assert!(k.contains(&(Kind::Directive, "fcc")));
        assert!(k.contains(&(Kind::Str, "/HI THERE/")));
        assert_eq!(k.last().unwrap(), &(Kind::Comment, "greeting"));
        let k = kinds("\tprint\tmsg");
        assert!(k.contains(&(Kind::Macro, "print")));
        let k = kinds("\tLDA\t#'A");
        assert!(k.contains(&(Kind::Str, "'A")));
        let k = kinds("x\tEQU\t$40+X");
        assert!(
            !k.iter().any(|(k, _)| *k == Kind::Register),
            "no registers in EQU"
        );
    }

    #[test]
    fn tabs_land_on_eight_column_stops() {
        let w = TabWidths {
            space: 6.0,
            tab_glyph: 24.0,
        };
        let text = "LOOP\tLDA\t#1\n\tNOP";
        let job = layout_job(text, FontId::monospace(10.0), true, &[], &[], &[], Some(w));
        assert_eq!(job.text, text);
        let after = |needle: &str| {
            let start = job.text.find(needle).unwrap();
            job.sections
                .iter()
                .find(|s| s.byte_range.start.0 == start)
                .unwrap()
                .leading_space
        };
        assert_eq!(after("LDA"), 0.0);
        assert_eq!(after("NOP"), 24.0);
    }
}
