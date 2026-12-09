//! Parser for lwasm listings (`--list=FILE --symbols`).
//!
//! A listing row looks like
//!
//! ```text
//! 1000 8E100D           (            t.asm):00004 [3]             LDX     #msg
//!      0040             (            t.asm):00001                 DATA    EQU     $40
//!      41204C4F4E472053
//! ```
//!
//! columns 0-3 = address, 5-20 = up to 8 bytes (or the value of an EQU when
//! there is no address), then `(file):line`, where `file` is the last 17
//! characters of the file name (a macro name for macro expansion lines),
//! then an optional cycle count `[n]` (6809) or `(n)` (6309), then the
//! source. Longer byte runs continue on rows holding only bytes. The symbol
//! table follows `Symbol Table:` as `[ G] name   value`.

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ListRow {
    /// File (or macro) tag, trimmed.
    pub tag: String,
    /// Line number within that file or macro.
    pub line: usize,
    pub address: Option<u32>,
    pub bytes: Vec<u8>,
    /// Value shown for lines without an address (EQU, SET, ...).
    pub value: Option<u32>,
    /// Cycle count text without brackets, e.g. `4+1`.
    pub cycles: Option<String>,
    /// True when the cycle count is in 6309 native form `(n)`.
    pub cycles_6309: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Symbol {
    pub name: String,
    pub value: u32,
    /// The flag letters between the brackets, e.g. `G` (global), `L` (local).
    pub flags: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Listing {
    pub rows: Vec<ListRow>,
    pub symbols: Vec<Symbol>,
}

fn hex_bytes(text: &str) -> Option<Vec<u8>> {
    if text.is_empty()
        || !text.len().is_multiple_of(2)
        || !text.bytes().all(|b| b.is_ascii_hexdigit())
    {
        return None;
    }
    (0..text.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&text[i..i + 2], 16).ok())
        .collect()
}

/// Splits `(tag):NNNNN rest` found at byte `open` of `row`.
fn tag_and_line(row: &str, open: usize) -> Option<(String, usize, &str)> {
    let close_colon = row[open..].find("):")? + open;
    let tag = row[open + 1..close_colon].trim().to_owned();
    let digits_start = close_colon + 2;
    let digits_end = row[digits_start..]
        .find(|c: char| !c.is_ascii_digit())
        .map_or(row.len(), |i| digits_start + i);
    if digits_end == digits_start {
        return None;
    }
    let line = row[digits_start..digits_end].parse().ok()?;
    Some((tag, line, &row[digits_end..]))
}

pub fn parse(text: &str) -> Listing {
    let mut listing = Listing::default();
    let mut in_symbols = false;
    for raw in text.lines() {
        let row = raw.trim_end_matches('\r');
        if row.trim().is_empty() {
            continue;
        }
        if in_symbols {
            if let Some(symbol) = parse_symbol(row) {
                listing.symbols.push(symbol);
            }
            continue;
        }
        if row.starts_with("Symbol Table:") {
            in_symbols = true;
            continue;
        }
        if row.starts_with("Warning") {
            continue;
        }
        // Byte continuation row: 5 blanks then hex only.
        if row.starts_with("     ")
            && !row.contains('(')
            && let Some(bytes) = hex_bytes(row.trim())
        {
            if let Some(last) = listing.rows.last_mut() {
                last.bytes.extend(bytes);
            }
            continue;
        }
        // The `(` of the file tag: at column 22 normally; search from the
        // last blank before a `):digits` to be safe with odd widths.
        let Some(open) = row.find('(') else {
            continue;
        };
        let Some((tag, line, rest)) = tag_and_line(row, open) else {
            continue;
        };
        let head = &row[..open];
        let address_text = head.get(0..4).unwrap_or("").trim();
        let address = (address_text.len() == 4)
            .then(|| u32::from_str_radix(address_text, 16).ok())
            .flatten();
        let data_text = head.get(4..).unwrap_or("").trim();
        let mut bytes = Vec::new();
        let mut value = None;
        if !data_text.is_empty() {
            if address.is_some() {
                bytes = hex_bytes(data_text).unwrap_or_default();
            } else {
                value = u32::from_str_radix(data_text, 16).ok();
            }
        }
        let rest = rest.strip_prefix(' ').unwrap_or(rest);
        let (cycles, cycles_6309) = match rest.chars().next() {
            Some(open @ ('[' | '(')) => {
                let close = if open == '[' { ']' } else { ')' };
                match rest.find(close) {
                    Some(end) => (Some(rest[1..end].to_owned()), open == '('),
                    None => (None, false),
                }
            }
            _ => (None, false),
        };
        listing.rows.push(ListRow {
            tag,
            line,
            address,
            bytes,
            value,
            cycles,
            cycles_6309,
        });
    }
    listing
}

fn parse_symbol(row: &str) -> Option<Symbol> {
    let row = row.trim_end();
    let rest = row.strip_prefix('[')?;
    let close = rest.find(']')?;
    let flags = rest[..close].trim().to_owned();
    let mut parts = rest[close + 1..].split_whitespace();
    let name = parts.next()?.to_owned();
    let value = u32::from_str_radix(parts.next()?, 16).ok()?;
    Some(Symbol { name, value, flags })
}

/// One line of the main source file with everything it produced: its own
/// bytes plus those of INCLUDE files and macro expansions it started.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct LineRecord {
    /// 1-based line in the main source.
    pub line: usize,
    pub address: Option<u32>,
    pub bytes: Vec<u8>,
    pub value: Option<u32>,
    pub cycles: Option<String>,
    /// Bytes that came from an include file or macro expansion.
    pub expanded: bool,
}

/// Per-main-line records, indexed by line (index 0 = line 1). `is_main`
/// says whether a row tag is the main source file.
pub fn line_records(
    listing: &Listing,
    line_count: usize,
    is_main: impl Fn(&str) -> bool,
) -> Vec<LineRecord> {
    let mut records: Vec<LineRecord> = (1..=line_count)
        .map(|line| LineRecord {
            line,
            ..Default::default()
        })
        .collect();
    let mut current: Option<usize> = None;
    for row in &listing.rows {
        if is_main(&row.tag) {
            current = Some(row.line);
            if let Some(rec) = records.get_mut(row.line.wrapping_sub(1)) {
                if rec.address.is_none() {
                    rec.address = row.address;
                }
                rec.bytes.extend(&row.bytes);
                rec.value = rec.value.or(row.value);
                if rec.cycles.is_none() {
                    rec.cycles = row.cycles.clone();
                }
            }
        } else if let Some(line) = current
            && let Some(rec) = records.get_mut(line - 1)
            && !row.bytes.is_empty()
        {
            if rec.bytes.is_empty() {
                rec.address = row.address;
            }
            rec.bytes.extend(&row.bytes);
            rec.expanded = true;
        }
    }
    records
}

/// Every byte with its address and the main-source line that produced it.
pub fn placed_bytes(
    listing: &Listing,
    is_main: impl Fn(&str) -> bool,
) -> Vec<(u32, u8, usize, ByteRole)> {
    let mut out = Vec::new();
    let mut current = 0;
    for row in &listing.rows {
        let main = is_main(&row.tag);
        if main {
            current = row.line;
        }
        let Some(start) = row.address else {
            continue;
        };
        for (offset, byte) in row.bytes.iter().enumerate() {
            let role = if row.cycles.is_none() {
                ByteRole::Data
            } else if offset == 0 || (offset == 1 && matches!(row.bytes[0], 0x10 | 0x11)) {
                ByteRole::Opcode
            } else {
                ByteRole::Operand
            };
            out.push((start + offset as u32, *byte, current, role));
        }
    }
    out
}

/// What a byte is, for colouring the Memory tab. Lines with a cycle count
/// are instructions; other bytes are data (FCB, FCC, ...).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ByteRole {
    Opcode,
    Operand,
    Data,
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str =
        "     0040             (            t.asm):00001         DATA    EQU     $40\r
                      (            t.asm):00002                 ORG     $1000\r
1000 8612             (            t.asm):00003 [2]     start   LDA     #$12\r
1002 5448495320495320 (            t.asm):00004         msg     FCC     \"THIS IS A\"\r
     41\r
                      (            t.asm):00005                 INCLUDE inc.asm\r
100B 39               (          inc.asm):00001 [5]     sub     RTS\r
                      (            t.asm):00006                 m1      #1\r
100C 8601             (               m1):00001 [2]             LDA #1\r
100E 3005             (            t.asm):00007 [4+1]           LEAX 5,X\r
Warning: Error careful\r
\r
Symbol Table:\r
[ G] DATA                             0040\r
[ L] loop@                            1005\r
[ G] big                              12345\r
";

    #[test]
    fn rows_bytes_values_cycles() {
        let l = parse(SAMPLE);
        assert_eq!(l.rows.len(), 9);
        assert_eq!(l.rows[0].value, Some(0x40));
        assert_eq!(l.rows[0].address, None);
        assert_eq!(l.rows[2].address, Some(0x1000));
        assert_eq!(l.rows[2].bytes, vec![0x86, 0x12]);
        assert_eq!(l.rows[2].cycles.as_deref(), Some("2"));
        assert_eq!(l.rows[3].bytes.len(), 9, "continuation row joined");
        assert_eq!(l.rows[5].tag, "inc.asm");
        assert_eq!(l.rows[7].tag, "m1");
        assert_eq!(l.rows[8].cycles.as_deref(), Some("4+1"));
        assert_eq!(l.symbols.len(), 3);
        assert_eq!(l.symbols[1].name, "loop@");
        assert_eq!(l.symbols[1].flags, "L");
        assert_eq!(l.symbols[2].value, 0x12345);
    }

    #[test]
    fn include_and_macro_bytes_belong_to_the_calling_line() {
        let l = parse(SAMPLE);
        let recs = line_records(&l, 8, |t| t == "t.asm");
        assert_eq!(
            recs[4].bytes,
            vec![0x39],
            "INCLUDE line gets the file's bytes"
        );
        assert_eq!(recs[4].address, Some(0x100B));
        assert!(recs[4].expanded);
        assert_eq!(recs[5].bytes, vec![0x86, 0x01], "macro call line");
        assert_eq!(recs[6].cycles.as_deref(), Some("4+1"));
        assert_eq!(recs[0].value, Some(0x40));
        let placed = placed_bytes(&l, |t| t == "t.asm");
        assert_eq!(placed[0], (0x1000, 0x86, 3, ByteRole::Opcode));
        assert_eq!(placed[1].3, ByteRole::Operand);
        assert_eq!(placed[2].3, ByteRole::Data);
        assert!(placed.iter().any(|p| p.0 == 0x100B && p.2 == 5));
    }

    #[test]
    fn six309_cycles_in_parentheses() {
        let l = parse(
            "2029 8601             (               m1):00001 (2)      LDA #1\n\
             202F 113812           (            u.asm):00010 (6+?)    TFM X+,Y+\n",
        );
        assert_eq!(l.rows[0].cycles.as_deref(), Some("2"));
        assert!(l.rows[0].cycles_6309);
        assert_eq!(l.rows[1].cycles.as_deref(), Some("6+?"));
    }
}
