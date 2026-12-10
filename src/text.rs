//! Source text helpers: reading/writing old files, and splitting a source
//! line into lwasm's fields (label, opcode, operand, comment).
//!
//! lwasm rules (manual section 3.3): a symbol starts in column 1; the
//! opcode follows whitespace; the operand cannot contain whitespace except
//! inside delimited strings, so the first whitespace after the operand starts
//! the comment (no `;` needed). Lines starting with `*`, `;` or `#` are
//! comments. Instructions without an operand treat the rest as a comment.

use std::ops::Range;

/// Decoded file text. Files that are not valid UTF-8 are read as Latin-1
/// (one char per byte) and written back the same way, so old sources keep
/// their exact bytes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Decoded {
    pub text: String,
    pub latin1: bool,
    pub crlf: bool,
}

pub fn decode(bytes: &[u8]) -> Decoded {
    let (text, latin1) = match std::str::from_utf8(bytes) {
        Ok(text) => (text.to_owned(), false),
        Err(_) => (bytes.iter().map(|&b| b as char).collect(), true),
    };
    let crlf = text.contains("\r\n") || !text.contains('\n');
    let text = text.replace("\r\n", "\n").replace('\r', "\n");
    Decoded { text, latin1, crlf }
}

/// Encodes editor text (LF) for disk: CRLF or LF, UTF-8 or Latin-1.
/// Characters that do not fit Latin-1 become `?`.
pub fn encode(text: &str, latin1: bool, crlf: bool) -> Vec<u8> {
    let text = if crlf {
        text.replace("\r\n", "\n").replace('\n', "\r\n")
    } else {
        text.to_owned()
    };
    if latin1 {
        text.chars()
            .map(|c| if (c as u32) < 0x100 { c as u8 } else { b'?' })
            .collect()
    } else {
        text.into_bytes()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LineKind {
    Blank,
    /// Whole-line comment (`*`, `;` or `#` in column 1).
    Comment,
    Code,
}

/// Byte ranges of the fields of one line (without the line end).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Fields {
    pub kind: LineKind,
    pub label: Option<Range<usize>>,
    pub opcode: Option<Range<usize>>,
    pub operand: Option<Range<usize>>,
    pub comment: Option<Range<usize>>,
}

impl Fields {
    pub fn label<'a>(&self, line: &'a str) -> Option<&'a str> {
        self.label.clone().map(|r| &line[r])
    }
    pub fn opcode<'a>(&self, line: &'a str) -> Option<&'a str> {
        self.opcode.clone().map(|r| &line[r])
    }
    pub fn operand<'a>(&self, line: &'a str) -> Option<&'a str> {
        self.operand.clone().map(|r| &line[r])
    }
}

/// Directives whose operand is a delimited string (`FCC /A B/`).
pub fn is_string_directive(op: &str) -> bool {
    matches!(
        op.to_ascii_uppercase().as_str(),
        "FCC" | "FCN" | "FCS" | ".ASCII" | ".ASCIZ" | ".ASCIS" | ".STR" | ".STRZ" | ".STRS"
    )
}

/// Directives whose operand is free text up to the end of the line.
pub fn is_message_directive(op: &str) -> bool {
    matches!(
        op.to_ascii_uppercase().as_str(),
        "ERROR" | "WARNING" | ".MODULE" | "NAM" | "TTL"
    )
}

fn is_ws(c: char) -> bool {
    c == ' ' || c == '\t'
}

fn skip_ws(line: &str, from: usize) -> usize {
    line[from..]
        .char_indices()
        .find(|(_, c)| !is_ws(*c))
        .map_or(line.len(), |(i, _)| from + i)
}

fn token_end(line: &str, from: usize) -> usize {
    line[from..]
        .char_indices()
        .find(|(_, c)| is_ws(*c))
        .map_or(line.len(), |(i, _)| from + i)
}

/// End of a generic operand starting at `from`: the first whitespace that
/// is not part of a character constant (`'x` takes one char, `"xy` two).
fn operand_end(line: &str, from: usize) -> usize {
    let mut chars = line[from..].char_indices().peekable();
    while let Some((i, c)) = chars.next() {
        match c {
            '\'' => {
                chars.next();
            }
            '"' => {
                chars.next();
                chars.next();
            }
            c if is_ws(c) => return from + i,
            _ => {}
        }
    }
    line.len()
}

/// End of a delimited string operand (`/text/`), then up to the next
/// whitespace (m80ext allows `FCC "TEXT",13,0`).
fn string_operand_end(line: &str, from: usize) -> usize {
    let mut it = line[from..].char_indices();
    let Some((_, delim)) = it.next() else {
        return line.len();
    };
    let close = it
        .find(|(_, c)| *c == delim)
        .map(|(i, c)| from + i + c.len_utf8());
    match close {
        Some(end) => token_end(line, end),
        None => line.len(),
    }
}

/// Splits one line into fields. `no_operand(opcode)` says whether the
/// opcode takes no operand (then the rest of the line is a comment).
pub fn fields_with(line: &str, no_operand: impl Fn(&str) -> bool) -> Fields {
    let line = line.strip_suffix('\r').unwrap_or(line);
    let mut f = Fields {
        kind: LineKind::Code,
        label: None,
        opcode: None,
        operand: None,
        comment: None,
    };
    if line.trim().is_empty() {
        f.kind = LineKind::Blank;
        return f;
    }
    let upper_start = line
        .get(..line.len().min(12))
        .unwrap_or("")
        .to_ascii_uppercase();
    let star_pragma = upper_start.starts_with("*PRAGMA");
    if !star_pragma && line.starts_with(['*', ';', '#']) {
        f.kind = LineKind::Comment;
        f.comment = Some(0..line.len());
        return f;
    }
    let mut pos = 0;
    if !star_pragma && !line.starts_with(is_ws) {
        let end = token_end(line, 0);
        f.label = Some(0..end);
        pos = end;
    }
    let mut start = skip_ws(line, pos);
    if start >= line.len() {
        return f;
    }
    // lwasm also takes an indented label when it ends with a colon.
    if f.label.is_none() {
        let end = token_end(line, start);
        if end > start + 1 && line[start..end].ends_with(':') {
            f.label = Some(start..end);
            start = skip_ws(line, end);
            if start >= line.len() {
                return f;
            }
        }
    }
    if line[start..].starts_with(';') {
        f.comment = Some(start..line.len());
        return f;
    }
    let end = token_end(line, start);
    f.opcode = Some(start..end);
    let opcode = &line[start..end];
    let rest = skip_ws(line, end);
    if rest >= line.len() {
        return f;
    }
    if no_operand(opcode) || line[rest..].starts_with(';') {
        f.comment = Some(rest..line.len());
        return f;
    }
    let operand_end = if is_message_directive(opcode) {
        line.trim_end().len()
    } else if is_string_directive(opcode) {
        string_operand_end(line, rest)
    } else if line[rest..].starts_with('"') {
        // Quoted file names (INCLUDE "my file.asm") and strings.
        string_operand_end(line, rest)
    } else {
        operand_end(line, rest)
    };
    f.operand = Some(rest..operand_end);
    let comment = skip_ws(line, operand_end);
    if comment < line.len() {
        f.comment = Some(comment..line.len());
    }
    f
}

/// [`fields_with`] using the lwasm instruction and directive tables.
pub fn fields(line: &str) -> Fields {
    fields_with(line, crate::reference::takes_no_operand)
}

/// Char index of the start of each line, plus the total char count at the
/// end (so `starts[n]..starts[n+1]` covers line n+1 and its `\n`).
pub fn line_char_starts(text: &str) -> Vec<usize> {
    let mut starts = vec![0];
    let mut count = 0;
    for c in text.chars() {
        count += 1;
        if c == '\n' {
            starts.push(count);
        }
    }
    starts
}

#[cfg(test)]
mod tests {
    #[test]
    fn indented_label_with_colon() {
        let line = "  next:\tNOP\t; c";
        let f = fields(line);
        assert_eq!(f.label(line), Some("next:"));
        assert_eq!(f.opcode(line), Some("NOP"));
        let line = "  next:";
        let f = fields(line);
        assert_eq!((f.label(line), f.opcode(line)), (Some("next:"), None));
        let line = "  start";
        let f = fields(line);
        assert_eq!((f.label(line), f.opcode(line)), (None, Some("start")));
    }

    use super::*;

    fn parts(line: &str) -> (Option<&str>, Option<&str>, Option<&str>, Option<&str>) {
        let f = fields(line);
        (
            f.label(line),
            f.opcode(line),
            f.operand(line),
            f.comment.map(|r| &line[r]),
        )
    }

    #[test]
    fn comment_needs_no_semicolon() {
        assert_eq!(
            parts("start\tLDA\t#$12\tload it"),
            (Some("start"), Some("LDA"), Some("#$12"), Some("load it"))
        );
        assert_eq!(
            parts(" NOP do nothing"),
            (None, Some("NOP"), None, Some("do nothing"))
        );
        assert_eq!(parts("* all comment").3, Some("* all comment"));
        assert_eq!(parts("; all comment").3, Some("; all comment"));
        assert_eq!(parts("#line 4").3, Some("#line 4"));
    }

    #[test]
    fn strings_keep_their_blanks() {
        assert_eq!(
            parts("msg FCC /A B/ text").2,
            Some("/A B/"),
            "delimited FCC string"
        );
        assert_eq!(parts(" FCN \"HI THERE\",13 x").2, Some("\"HI THERE\",13"));
        assert_eq!(
            parts(" LDA #' ").2,
            Some("#' "),
            "'x constant may be a blank"
        );
        assert_eq!(parts(" LDD #\"AB  next").2, Some("#\"AB"));
        assert_eq!(parts(" ERROR this is bad  ").2, Some("this is bad"));
        assert_eq!(
            parts(" INCLUDE \"my file.asm\" comment").2,
            Some("\"my file.asm\"")
        );
    }

    #[test]
    fn labels_and_star_pragma() {
        assert_eq!(parts("loop@").0, Some("loop@"));
        let p = parts("*PRAGMA nolist");
        assert_eq!((p.1, p.2), (Some("*PRAGMA"), Some("nolist")));
        assert_eq!(fields("   ").kind, LineKind::Blank);
        assert_eq!(parts("x\r").0, Some("x"));
    }

    #[test]
    fn latin1_and_crlf_round_trip() {
        let bytes = b"\tFCC\t/\xe9t\xe9/\r\n\tEND\r\n";
        let d = decode(bytes);
        assert!(d.latin1 && d.crlf);
        assert_eq!(d.text, "\tFCC\t/\u{e9}t\u{e9}/\n\tEND\n");
        assert_eq!(encode(&d.text, d.latin1, d.crlf), bytes);
        let d = decode("a\nb\n".as_bytes());
        assert!(!d.latin1 && !d.crlf);
    }

    #[test]
    fn char_starts() {
        assert_eq!(line_char_starts("ab\nc\n"), vec![0, 3, 5]);
        assert_eq!(line_char_starts("é\nx"), vec![0, 2]);
    }
}
