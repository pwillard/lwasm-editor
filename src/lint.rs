//! Line checks shown before assembling: words in the wrong field (label
//! versus instruction) and names that differ from a label only by case.
//! Each rule was checked against lwasm (see tests/lwasm_run.rs).

use std::collections::{HashMap, HashSet};
use std::ops::Range;

use crate::gui::highlight::{self, Kind};
use crate::text::{self, LineKind};

/// Labels and macro names defined in one source.
#[derive(Debug, Default, Clone)]
pub struct Names {
    exact: HashSet<String>,
    /// Lower-case name -> the label as written (first definition).
    by_lower: HashMap<String, String>,
    /// MACRO and STRUCT names (upper case: lwasm matches opcodes in any case).
    macros: HashSet<String>,
    /// PRAGMA symbolnocase: labels match in any case.
    nocase: bool,
}

/// A label's name without the colon lwasm allows after it.
pub fn label_name(label: &str) -> &str {
    label.strip_suffix(':').unwrap_or(label)
}

impl Names {
    pub fn from_source(source: &str) -> Self {
        let mut names = Self::default();
        for line in source.split('\n') {
            let f = text::fields(line);
            if f.kind != LineKind::Code {
                continue;
            }
            let opcode = f.opcode(line).unwrap_or("").to_ascii_uppercase();
            if matches!(
                opcode.as_str(),
                "PRAGMA" | "OPT" | "*PRAGMA" | "*PRAGMAPUSH"
            ) && f.operand(line).is_some_and(|o| {
                let o = o.to_ascii_lowercase();
                o.contains("symbolnocase") || o.contains("nosymbolcase")
            }) {
                names.nocase = true;
            }
            let Some(label) = f.label(line).map(label_name) else {
                continue;
            };
            if label.is_empty() {
                continue;
            }
            if opcode == "MACRO" || opcode == "STRUCT" {
                names.macros.insert(label.to_ascii_uppercase());
            }
            names.exact.insert(label.to_owned());
            names
                .by_lower
                .entry(label.to_lowercase())
                .or_insert_with(|| label.to_owned());
        }
        names
    }

    pub fn is_label(&self, name: &str) -> bool {
        self.exact.contains(name)
    }

    pub fn is_macro(&self, name: &str) -> bool {
        self.macros.contains(&name.to_ascii_uppercase())
    }

    /// The label `name` was probably meant to be: same letters, other case.
    pub fn case_twin(&self, name: &str) -> Option<&str> {
        if self.nocase || self.exact.contains(name) {
            return None;
        }
        self.by_lower.get(&name.to_lowercase()).map(String::as_str)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Hint {
    /// An instruction or directive in column 1: lwasm reads it as a label.
    KeywordInColumn1(String),
    /// An indented word alone on its line that is no instruction, directive
    /// or macro: lwasm says "Bad opcode"; probably a label.
    IndentedLabel(String),
    /// A name used in an operand that is not a label, but a label differs
    /// from it only by case.
    CaseMismatch { used: String, defined: String },
}

impl Hint {
    pub fn message(&self) -> String {
        match self {
            Hint::KeywordInColumn1(word) => format!(
                "{word} is in column 1, so lwasm reads it as a label. Put a Tab or space in front of it."
            ),
            Hint::IndentedLabel(word) => format!(
                "{word} is not an instruction, directive or macro, and it is indented, so lwasm \
                 reads it as one (\"Bad opcode\"). If it is a label, start it in column 1 \
                 (Shift+Enter starts a line there) or end it with a colon: {word}:"
            ),
            Hint::CaseMismatch { used, defined } => format!(
                "{used} is not defined, but {defined} is: lwasm tells upper and lower case \
                 apart in names. Write {defined}."
            ),
        }
    }
}

/// Symbol-like words in the operand field of `line` (not numbers, strings
/// or registers).
pub fn operand_words(line: &str) -> Vec<Range<usize>> {
    let f = text::fields(line);
    let Some(operand) = f.operand.clone() else {
        return Vec::new();
    };
    let word_char = |c: char| c.is_alphanumeric() || matches!(c, '_' | '.' | '@' | '?' | '$');
    let mut words = Vec::new();
    for (kind, r) in highlight::spans(line) {
        if kind != Kind::Plain || r.end <= operand.start || r.start >= operand.end {
            continue;
        }
        let r = r.start.max(operand.start)..r.end.min(operand.end);
        let mut start = None;
        for (i, c) in line[r.clone()].char_indices().chain([(r.len(), ' ')]) {
            match (start, word_char(c) && i < r.len()) {
                (None, true) => start = Some(i),
                (Some(s), false) => {
                    let first = line[r.start + s..].chars().next().unwrap_or(' ');
                    if first.is_alphabetic() || matches!(first, '_' | '.' | '@' | '?') {
                        words.push(r.start + s..r.start + i);
                    }
                    start = None;
                }
                _ => {}
            }
        }
    }
    words
}

/// Checks for one line; ranges are byte ranges in `line`.
pub fn line_hints(line: &str, names: &Names) -> Vec<(Range<usize>, Hint)> {
    let line = line.strip_suffix('\r').unwrap_or(line);
    let f = text::fields(line);
    let mut hints = Vec::new();
    if f.kind != LineKind::Code {
        return hints;
    }
    let known = |w: &str| {
        crate::reference::instruction(w).is_some() || crate::reference::directive(w).is_some()
    };
    if let (Some(range), None) = (f.label.clone(), f.opcode.as_ref())
        && range.start == 0
        && known(&line[range.clone()])
    {
        hints.push((
            range.clone(),
            Hint::KeywordInColumn1(line[range].to_ascii_uppercase()),
        ));
    }
    if let (None, Some(range), None) = (f.label.as_ref(), f.opcode.clone(), f.operand.as_ref()) {
        let word = &line[range.clone()];
        if !known(word) && !names.is_macro(word) {
            hints.push((range, Hint::IndentedLabel(word.to_owned())));
        }
    }
    for range in operand_words(line) {
        let used = &line[range.clone()];
        if let Some(defined) = names.case_twin(used) {
            hints.push((
                range,
                Hint::CaseMismatch {
                    used: used.to_owned(),
                    defined: defined.to_owned(),
                },
            ));
        }
    }
    hints
}

/// Hints for a whole source: (1-based line, byte range in that line, hint).
pub fn source_hints(source: &str) -> Vec<(usize, Range<usize>, Hint)> {
    let names = Names::from_source(source);
    source
        .split('\n')
        .enumerate()
        .flat_map(|(i, line)| {
            line_hints(line, &names)
                .into_iter()
                .map(move |(r, h)| (i + 1, r, h))
        })
        .collect()
}

/// 1-based lines whose operand uses `name` (exactly as written).
pub fn uses_of(source: &str, name: &str) -> Vec<usize> {
    source
        .split('\n')
        .enumerate()
        .filter(|(_, line)| operand_words(line).into_iter().any(|r| &line[r] == name))
        .map(|(i, _)| i + 1)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const SRC: &str = "\tpragma\t6309\n\tORG\t$3F00\nStart\n\tldq\t#1000\nRTS\n  begin\nloop@\tBRA\tloop@\nshow\tMACRO\n\tNOP\n\tENDM\n\tSHOW\n  done:\tNOP\n\tLDX\t#START\n\tFCC\t/start/\n\tEND\tstart\n";

    fn hints() -> Vec<(usize, Hint)> {
        source_hints(SRC)
            .into_iter()
            .map(|(l, _, h)| (l, h))
            .collect()
    }

    #[test]
    fn finds_field_and_case_mistakes() {
        assert_eq!(
            hints(),
            vec![
                (5, Hint::KeywordInColumn1("RTS".into())),
                (6, Hint::IndentedLabel("begin".into())),
                (
                    13,
                    Hint::CaseMismatch {
                        used: "START".into(),
                        defined: "Start".into()
                    }
                ),
                (
                    15,
                    Hint::CaseMismatch {
                        used: "start".into(),
                        defined: "Start".into()
                    }
                ),
            ]
        );
    }

    #[test]
    fn nocase_pragma_silences_case_hints() {
        let src = format!("\tPRAGMA\tsymbolnocase\n{SRC}");
        assert!(
            source_hints(&src)
                .iter()
                .all(|(_, _, h)| !matches!(h, Hint::CaseMismatch { .. }))
        );
    }

    #[test]
    fn uses_are_found() {
        assert_eq!(uses_of(SRC, "loop@"), vec![7]);
        assert_eq!(uses_of(SRC, "Start"), Vec::<usize>::new());
    }
}
