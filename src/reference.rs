//! Help data for the editor: instructions (opcodes, sizes, cycles, flags),
//! lwasm directives and pragmas, and `line_info` for the help bar.
//!
//! The instruction table in `reference_data.rs` is generated: opcodes,
//! sizes and cycle counts were measured with lwasm.exe itself
//! (`tools/probe_lwasm.py`), summaries and flags come from Darren Atkinson's
//! "Motorola 6809 and Hitachi 6309 Programmers Reference" (2009). Directive
//! and pragma texts follow the LWTOOLS manual (chapter 3).

#[path = "reference_data.rs"]
mod data;

pub use data::INSTRUCTIONS;

use crate::lwasm::Cpu;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    Inherent,
    Immediate,
    Direct,
    Extended,
    Indexed,
    Relative,
    Registers,
    Stack,
    MemDirect,
    MemExtended,
    MemIndexed,
    Bit,
    TfmPlusPlus,
    TfmMinusMinus,
    TfmPlusNone,
    TfmNonePlus,
}

impl Mode {
    pub fn name(self) -> &'static str {
        match self {
            Mode::Inherent => "inherent",
            Mode::Immediate => "immediate",
            Mode::Direct => "direct",
            Mode::Extended => "extended",
            Mode::Indexed => "indexed",
            Mode::Relative => "relative",
            Mode::Registers => "register",
            Mode::Stack => "register list",
            Mode::MemDirect => "imm, direct",
            Mode::MemExtended => "imm, extended",
            Mode::MemIndexed => "imm, indexed",
            Mode::Bit => "bit",
            Mode::TfmPlusPlus => "r+,r+",
            Mode::TfmMinusMinus => "r-,r-",
            Mode::TfmPlusNone => "r+,r",
            Mode::TfmNonePlus => "r,r+",
        }
    }

    /// Operand pattern shown in the help bar.
    pub fn pattern(self) -> &'static str {
        match self {
            Mode::Inherent => "",
            Mode::Immediate => "#value",
            Mode::Direct => "<addr",
            Mode::Extended => ">addr",
            Mode::Indexed => "n,X  ,X+  [n,Y] ...",
            Mode::Relative => "label",
            Mode::Registers => "r0,r1",
            Mode::Stack => "A,B,X,...",
            Mode::MemDirect => "#v,<addr",
            Mode::MemExtended => "#v,>addr",
            Mode::MemIndexed => "#v,n,X",
            Mode::Bit => "A,bit,bit,<addr",
            Mode::TfmPlusPlus => "X+,Y+",
            Mode::TfmMinusMinus => "X-,Y-",
            Mode::TfmPlusNone => "X+,Y",
            Mode::TfmNonePlus => "X,Y+",
        }
    }
}

/// Whether an instruction exists on a CPU.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Avail {
    Native,
    /// Only with this pragma (6800compat, 6809conv, 6309conv).
    Pragma(&'static str),
    No,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Form {
    pub mode: Mode,
    /// Hex opcode (for inherent forms: the whole instruction or sequence).
    pub opcode_6809: &'static str,
    pub bytes_6809: &'static str,
    pub cycles_6809: &'static str,
    pub opcode_6309: &'static str,
    pub bytes_6309: &'static str,
    /// 6309 native-mode cycles.
    pub cycles_6309: &'static str,
}

impl Form {
    pub fn opcode(&self, cpu: Cpu) -> &'static str {
        match cpu {
            Cpu::M6809 => self.opcode_6809,
            Cpu::H6309 => self.opcode_6309,
        }
    }
    pub fn bytes(&self, cpu: Cpu) -> &'static str {
        match cpu {
            Cpu::M6809 => self.bytes_6809,
            Cpu::H6309 => self.bytes_6309,
        }
    }
    /// Does an assembled line starting with `bytes` use this form?
    pub fn matches(&self, cpu: Cpu, bytes: &[u8]) -> bool {
        let op = self.opcode(cpu);
        if op.is_empty() || op.len() / 2 > bytes.len() {
            return false;
        }
        let hex: String = bytes[..op.len() / 2]
            .iter()
            .map(|b| format!("{b:02X}"))
            .collect();
        hex == op
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Instruction {
    pub name: &'static str,
    pub summary: &'static str,
    /// Condition-code effect, one char per flag E F H I N Z V C:
    /// `*` changed, `-` unchanged, `0` cleared, `1` set, `?` undefined;
    /// empty when not known.
    pub flags: &'static str,
    pub on_6809: Avail,
    pub on_6309: Avail,
    /// Takes no operand (lwasm reads the rest of the line as a comment).
    pub inherent: bool,
    pub forms: &'static [Form],
}

impl Instruction {
    pub fn avail(&self, cpu: Cpu) -> Avail {
        match cpu {
            Cpu::M6809 => self.on_6809,
            Cpu::H6309 => self.on_6309,
        }
    }
}

pub fn instruction(name: &str) -> Option<&'static Instruction> {
    let upper = name.to_ascii_uppercase();
    INSTRUCTIONS
        .binary_search_by(|i| i.name.cmp(upper.as_str()))
        .ok()
        .map(|i| &INSTRUCTIONS[i])
}

/// "H N Z V C changed; V cleared" style text for the help bar.
pub fn describe_flags(flags: &str) -> String {
    if flags.is_empty() {
        return "see the 6809/6309 reference".into();
    }
    if flags.chars().all(|c| c == '-') {
        return "none changed".into();
    }
    let mut parts = Vec::new();
    for (state, word) in [
        ('*', "changed"),
        ('0', "cleared"),
        ('1', "set"),
        ('?', "undefined"),
    ] {
        let names: Vec<String> = "EFHINZVC"
            .chars()
            .zip(flags.chars())
            .filter(|(_, s)| *s == state)
            .map(|(n, _)| n.to_string())
            .collect();
        if !names.is_empty() {
            parts.push(format!("{} {word}", names.join(" ")));
        }
    }
    parts.join("; ")
}

/// An lwasm assembler directive.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Directive {
    pub names: &'static [&'static str],
    pub summary: &'static str,
    pub example: &'static str,
    /// Takes no operand.
    pub bare: bool,
}

macro_rules! d {
    ([$($n:literal),+], $s:literal, $e:literal) => {
        Directive { names: &[$($n),+], summary: $s, example: $e, bare: false }
    };
    ([$($n:literal),+], $s:literal, $e:literal, bare) => {
        Directive { names: &[$($n),+], summary: $s, example: $e, bare: true }
    };
}

pub static DIRECTIVES: &[Directive] = &[
    d!(
        ["FCB", ".DB", ".BYTE"],
        "Bytes: one or more 8-bit values, separated by commas.",
        "TABLE  FCB  1,2,$FF,'A"
    ),
    d!(
        ["FDB", ".DW", ".WORD"],
        "Words: one or more 16-bit values (high byte first).",
        "VECS   FDB  START,IRQ"
    ),
    d!(
        ["FQB", ".QUAD", ".4BYTE"],
        "Double words: one or more 32-bit values.",
        "BIG    FQB  $12345678"
    ),
    d!(
        ["FCC", ".ASCII", ".STR"],
        "Text. The first character is the delimiter and must end the string.",
        "MSG    FCC  /HELLO WORLD/"
    ),
    d!(
        ["FCN", ".ASCIZ", ".STRZ"],
        "Text followed by a zero byte (NUL-terminated).",
        "MSG    FCN  \"READY\""
    ),
    d!(
        ["FCS", ".ASCIS", ".STRS"],
        "Text with bit 7 set on the last character.",
        "CMD    FCS  /LIST/"
    ),
    d!(
        ["ZMB", "BSZ"],
        "Zero bytes: n bytes of $00 (n must be known in pass 1).",
        "BUF    ZMB  32"
    ),
    d!(["ZMD"], "Zero words: n 16-bit zeros.", "       ZMD  4"),
    d!(
        ["ZMQ"],
        "Zero double words: n 32-bit zeros.",
        "       ZMQ  2"
    ),
    d!(
        ["RMB", ".BLKB", ".DS", ".RS"],
        "Reserve n bytes (no data written; advances the address).",
        "COUNT  RMB  1"
    ),
    d!(["RMD"], "Reserve n words (2n bytes).", "PTRS   RMD  8"),
    d!(
        ["RMQ"],
        "Reserve n double words (4n bytes).",
        "       RMQ  1"
    ),
    d!(
        ["FILL"],
        "Insert size bytes of a value: FILL value,size.",
        "       FILL $FF,16"
    ),
    d!(
        ["INCLUDEBIN"],
        "Include a binary file as bytes: file[,start[,length]].",
        "FONT   INCLUDEBIN font.bin"
    ),
    d!(
        ["ORG"],
        "Set the assembly address (must be known in pass 1).",
        "       ORG  $3F00"
    ),
    d!(
        ["REORG"],
        "Go back to the address before the previous ORG (MACRO-80c).",
        "       REORG",
        bare
    ),
    d!(
        ["EQU", "="],
        "Give the label a value (once).",
        "SCREEN EQU  $0400"
    ),
    d!(
        ["SET"],
        "Give the label a value; SET may redefine it later.",
        "COUNT  SET  COUNT+1"
    ),
    d!(
        ["SETDP"],
        "Tell lwasm which page DP holds, for direct-page addressing (does not load DP).",
        "       SETDP $20"
    ),
    d!(
        ["ALIGN"],
        "Pad to a multiple of n: ALIGN n[,fill].",
        "       ALIGN 256"
    ),
    d!(
        ["IF", "IFNE"],
        "Assemble the following lines if the value is not zero (pass 1). End with ENDC.",
        "       IF   DEBUG"
    ),
    d!(
        ["IFEQ"],
        "Assemble if the value is zero.",
        "       IFEQ SIZE-8"
    ),
    d!(
        ["IFGT"],
        "Assemble if the value is greater than zero.",
        "       IFGT LEVEL"
    ),
    d!(
        ["IFGE"],
        "Assemble if the value is zero or more.",
        "       IFGE LEVEL-2"
    ),
    d!(
        ["IFLT"],
        "Assemble if the value is less than zero.",
        "       IFLT X"
    ),
    d!(
        ["IFLE"],
        "Assemble if the value is zero or less.",
        "       IFLE X"
    ),
    d!(
        ["IFDEF"],
        "Assemble if the symbol is defined at this point.",
        "       IFDEF COCO3"
    ),
    d!(
        ["IFNDEF"],
        "Assemble if the symbol is not defined at this point.",
        "       IFNDEF ROMSTART"
    ),
    d!(
        ["IFPRAGMA"],
        "Assemble if the pragma is in force.",
        "       IFPRAGMA 6309"
    ),
    d!(
        ["IFP1", "IFP2"],
        "Not supported by lwasm (warning, ignored): lwasm reads every file once.",
        "       IFP1"
    ),
    d!(
        ["IFC", "IFNC"],
        "Compare two strings (pragma asm09): IFC s1,s2.",
        "       IFC  \\1,X"
    ),
    d!(
        ["ELSE"],
        "Switch to the other branch of the IF.",
        "       ELSE",
        bare
    ),
    d!(
        ["ENDC", "ENDIF"],
        "End of an IF block.",
        "       ENDC",
        bare
    ),
    d!(
        ["MACRO"],
        "Start a macro definition named by the label; \\1..\\9 are the arguments. End with ENDM.",
        "PRINT  MACRO"
    ),
    d!(["ENDM"], "End of a macro definition.", "       ENDM", bare),
    d!(
        ["EXIT", "EXITM"],
        "Leave the macro expansion early (pragma asm09).",
        "       EXITM",
        bare
    ),
    d!(
        ["STRUCT"],
        "Start a structure named by the label; only RMB-style lines inside. End with ENDSTRUCT.",
        "POINT  STRUCT"
    ),
    d!(
        ["ENDSTRUCT", "ENDS"],
        "End of a structure definition.",
        "       ENDSTRUCT",
        bare
    ),
    d!(
        ["SECTION", "SECT", ".AREA"],
        "Code that follows goes into this section (object files, linked by LWLINK).",
        "       SECTION code"
    ),
    d!(
        ["ENDSECTION", "ENDSECT"],
        "End of the current section.",
        "       ENDSECTION",
        bare
    ),
    d!(
        ["EXTERN", "EXTERNAL", "IMPORT"],
        "The label is defined in another object file.",
        "PUTCHR EXTERN"
    ),
    d!(
        ["EXPORT", ".GLOBL"],
        "Make the symbol visible to other object files.",
        "       EXPORT START"
    ),
    d!(
        ["EXTDEP"],
        "Force a dependency on the symbol (object files).",
        "LIB    EXTDEP"
    ),
    d!(
        ["INCLUDE", "USE"],
        "Read another source file here. Quote names with blanks.",
        "       INCLUDE \"defs.asm\""
    ),
    d!(
        ["END"],
        "Stop assembling. The operand is the execution address (DECB).",
        "       END  START"
    ),
    d!(
        ["ERROR"],
        "Stop with this error message (use inside IF).",
        "       ERROR Too big"
    ),
    d!(
        ["WARNING"],
        "Print this warning; assembly continues.",
        "       WARNING Old code"
    ),
    d!(
        [".MODULE"],
        "Module name (ignored by the current output formats).",
        "       .MODULE prog"
    ),
    d!(
        ["OS9"],
        "OS-9 system call: SWI2 followed by the call number.",
        "       OS9  I$Write"
    ),
    d!(
        ["MOD"],
        "Start an OS-9 module: size,name,type,flags,exec,datasize.",
        "       MOD  EOM,NAME,TYP,REV,START,SIZE"
    ),
    d!(
        ["EMOD"],
        "End of an OS-9 module: writes the CRC.",
        "       EMOD",
        bare
    ),
    d!(
        ["PRAGMA"],
        "Turn assembler options on (or off with no...). Unknown pragmas are errors.",
        "       PRAGMA 6309,autobranchlength"
    ),
    d!(
        ["*PRAGMA"],
        "Like PRAGMA, but unknown pragmas are ignored; other assemblers see a comment.",
        "*PRAGMA nolist"
    ),
    d!(
        ["*PRAGMAPUSH"],
        "Save the state of the pragmas (per file).",
        "*PRAGMAPUSH nolist"
    ),
    d!(
        ["*PRAGMAPOP"],
        "Restore the pragmas saved by *PRAGMAPUSH.",
        "*PRAGMAPOP nolist"
    ),
    d!(
        ["OPT"],
        "Same as PRAGMA (for other assemblers); OPT c shows cycle counts in the listing.",
        "       OPT  c"
    ),
    d!(
        ["NAM", "TTL"],
        "Listing title (accepted for other assemblers).",
        "       NAM  MONITOR"
    ),
    d!(
        ["PAG", "PAGE", "SPC"],
        "Listing layout (accepted for other assemblers, no effect).",
        "       PAGE"
    ),
];

pub fn directive(name: &str) -> Option<&'static Directive> {
    let upper = name.to_ascii_uppercase();
    DIRECTIVES
        .iter()
        .find(|d| d.names.iter().any(|n| *n == upper))
}

/// lwasm pragmas (manual 3.10, 3.11, 3.12): name and what it does.
pub static PRAGMAS: &[(&str, &str)] = &[
    (
        "6800compat",
        "Accept 6800 instructions (ABA, CBA, INX, TAB, ...); assembled as 6809 code.",
    ),
    ("6809", "6809 only: 6309 instructions are errors."),
    (
        "6309",
        "Allow 6309 instructions; listing cycles in 6309 native timing.",
    ),
    (
        "6809conv",
        "6809 convenience instructions ASRD CLRD COMD LSLD LSRD NEGD TSTD.",
    ),
    (
        "6309conv",
        "6309 convenience instructions ASRQ CLRQ COMQ LSLE LSLF LSLQ LSRQ NEGE NEGF NEGW NEGQ TSTQ.",
    ),
    (
        "index0tonone",
        "Turn a zero offset into the no-offset indexed mode (on by default).",
    ),
    (
        "cescapes",
        "C escapes (\\n, \\t, ...) in FCC, FCS and FCN strings.",
    ),
    (
        "importundefexport",
        "EXPORT of an undefined symbol imports it (gcc6809 output).",
    ),
    (
        "undefextern",
        "Undefined symbols become external (object files).",
    ),
    ("export", "Export every symbol."),
    (
        "dollarlocal",
        "A $ in a symbol makes it local (default except for OS-9).",
    ),
    ("dollarnotlocal", "A $ in a symbol does not make it local."),
    (
        "pcaspcr",
        "Treat PC like PCR (offsets calculated to the operand).",
    ),
    (
        "shadow",
        "Allow macros with the name of an instruction or directive.",
    ),
    (
        "nolist",
        "Leave these lines (and their symbols) out of the listing.",
    ),
    (
        "nolistcode",
        "Like nolist, but also hides lines that make code.",
    ),
    (
        "autobranchlength",
        "Pick short or long branches automatically (< and > force).",
    ),
    (
        "nosymbolcase",
        "Symbols defined now are not case sensitive.",
    ),
    (
        "symbolnocase",
        "Symbols defined now are not case sensitive.",
    ),
    (
        "condundefzero",
        "Undefined symbols in IF conditions count as 0.",
    ),
    (
        "forwardrefmax",
        "Forward references use the largest size (default since 4.14).",
    ),
    (
        "operandsizewarning",
        "Warn where a smaller addressing mode or short branch would do.",
    ),
    ("qrts", "Allow ?RTS as a branch target (MACRO-80c)."),
    (
        "asm09",
        "Motorola ASM09 compatibility: IFC/IFNC, EXIT/EXITM, (a,X) macro args.",
    ),
    (
        "m80ext",
        "MACRO-80c compatibility: END in includes, LDD #'NO, FCC \"..\",13,0.",
    ),
    (
        "testmode",
        "Test mode for lwasm's own tests (;. expected bytes).",
    ),
    ("emuext", "Emulator extensions BREAK and LOG."),
    ("c", "Listing: cycle counts [n] (6809) or (n) (6309)."),
    ("cd", "Listing: detailed cycle counts, e.g. [4+1]."),
    ("ct", "Listing: running total of cycles."),
    ("cc", "Listing: clear the running cycle total."),
];

pub fn pragma_help(name: &str) -> Option<&'static str> {
    let lower = name.trim().to_ascii_lowercase();
    let base = PRAGMAS.iter().find(|(n, _)| *n == lower).map(|(_, h)| *h);
    base.or_else(|| {
        lower
            .strip_prefix("no")
            .and_then(|positive| PRAGMAS.iter().find(|(n, _)| *n == positive))
            .map(|(_, _)| "Turns the pragma without \"no\" off.")
    })
}

/// Does `opcode` take no operand (so the rest of the line is a comment)?
pub fn takes_no_operand(opcode: &str) -> bool {
    instruction(opcode).is_some_and(|i| i.inherent) || directive(opcode).is_some_and(|d| d.bare)
}

/// What the help bar shows for one line.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LineHelp {
    /// Blank, comment or label-only line: how lines are laid out.
    Layout,
    Instruction(&'static Instruction),
    Directive(&'static Directive, String),
    /// PRAGMA / OPT line: help for each pragma named.
    Pragmas(Vec<(String, Option<&'static str>)>),
    /// Not an instruction or directive: probably a macro call.
    Other(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LineInfo {
    pub help: LineHelp,
    /// An instruction or directive written in column 1, where lwasm reads
    /// it as a label.
    pub column1_keyword: Option<String>,
    /// An instruction that needs an operand has none: what it takes.
    pub missing_operand: Option<String>,
}

/// What an instruction's operand may be, for "needs an operand" help:
/// "#value, an address or indexed (n,X ...)".
pub fn operand_kinds(instruction: &Instruction) -> String {
    let mut kinds: Vec<&str> = Vec::new();
    for form in instruction.forms {
        let kind = match form.mode {
            Mode::Inherent => continue,
            Mode::Immediate => "#value",
            Mode::Direct | Mode::Extended => "an address",
            Mode::Indexed => "indexed (n,X  ,X+  [n,Y] ...)",
            Mode::Relative => "a label to branch to",
            Mode::Registers => "two registers (r0,r1)",
            Mode::Stack => "a register list (A,B,X ...)",
            Mode::MemDirect | Mode::MemExtended | Mode::MemIndexed => "#value, then an address",
            Mode::Bit => "register,bit,bit,address",
            Mode::TfmPlusPlus | Mode::TfmMinusMinus | Mode::TfmPlusNone | Mode::TfmNonePlus => {
                "two registers (X+,Y+ ...)"
            }
        };
        if !kinds.contains(&kind) {
            kinds.push(kind);
        }
    }
    match kinds.as_slice() {
        [] => String::new(),
        [one] => (*one).to_owned(),
        [rest @ .., last] => format!("{} or {last}", rest.join(", ")),
    }
}

/// The instruction cannot be written without an operand.
pub fn needs_operand(instruction: &Instruction) -> bool {
    !instruction.inherent
        && !instruction.forms.is_empty()
        && instruction.forms.iter().all(|f| f.mode != Mode::Inherent)
}

pub fn line_info(line: &str) -> LineInfo {
    let f = crate::text::fields(line);
    let column1_keyword = f.label(line).and_then(|label| {
        let known = instruction(label).is_some() || directive(label).is_some();
        (known && f.opcode.is_none()).then(|| label.to_ascii_uppercase())
    });
    let help = match f.opcode(line) {
        None => LineHelp::Layout,
        Some(op) => {
            let upper = op.to_ascii_uppercase();
            if matches!(
                upper.as_str(),
                "PRAGMA" | "*PRAGMA" | "*PRAGMAPUSH" | "*PRAGMAPOP" | "OPT"
            ) {
                let names = crate::lwasm::split_list(f.operand(line).unwrap_or(""));
                if names.is_empty() {
                    LineHelp::Directive(directive(&upper).expect("listed"), upper)
                } else {
                    LineHelp::Pragmas(
                        names
                            .into_iter()
                            .map(|n| {
                                let h = pragma_help(&n);
                                (n, h)
                            })
                            .collect(),
                    )
                }
            } else if let Some(i) = instruction(op) {
                LineHelp::Instruction(i)
            } else if let Some(d) = directive(op) {
                LineHelp::Directive(d, upper)
            } else {
                LineHelp::Other(op.to_owned())
            }
        }
    };
    let missing_operand = match &help {
        LineHelp::Instruction(i)
            if needs_operand(i) && f.operand(line).is_none_or(|o| o.trim().is_empty()) =>
        {
            Some(format!(
                "{} needs an operand: {}.",
                i.name,
                operand_kinds(i)
            ))
        }
        _ => None,
    };
    LineInfo {
        help,
        column1_keyword,
        missing_operand,
    }
}

/// The CPU in force at 1-based `line`: the last `PRAGMA`/`OPT` 6809 or 6309
/// above it, else `default` (the toolbar choice, given to lwasm as -9/-3).
pub fn cpu_at_line(source: &str, line: usize, default: Cpu) -> (Cpu, Option<usize>) {
    let mut cpu = (default, None);
    for (index, text) in source.split('\n').enumerate().take(line) {
        if let Some(found) = pragma_cpu(text) {
            cpu = (found, Some(index + 1));
        }
    }
    cpu
}

/// CPU set by a PRAGMA/OPT line, if it names 6809 or 6309.
pub fn pragma_cpu(text: &str) -> Option<Cpu> {
    let f = crate::text::fields(text);
    let op = f.opcode(text)?.to_ascii_uppercase();
    if !matches!(op.as_str(), "PRAGMA" | "*PRAGMA" | "OPT") {
        return None;
    }
    crate::lwasm::split_list(f.operand(text)?)
        .iter()
        .rev()
        .find_map(|p| match p.as_str() {
            "6809" => Some(Cpu::M6809),
            "6309" => Some(Cpu::H6309),
            _ => None,
        })
}

#[cfg(test)]
mod tests {
    #[test]
    fn every_instruction_and_directive_is_found() {
        let missing: Vec<&str> = INSTRUCTIONS
            .iter()
            .map(|i| i.name)
            .filter(|n| instruction(n).map(|i| i.name) != Some(*n))
            .collect();
        assert!(missing.is_empty(), "instructions not found: {missing:?}");
        let missing: Vec<&str> = DIRECTIVES
            .iter()
            .flat_map(|d| d.names.iter().copied())
            .filter(|n| directive(n).is_none())
            .collect();
        assert!(missing.is_empty(), "directives not found: {missing:?}");
    }

    use super::*;

    #[test]
    fn table_is_sorted_and_known() {
        assert!(INSTRUCTIONS.windows(2).all(|w| w[0].name < w[1].name));
        assert!(INSTRUCTIONS.len() > 250);
        let lda = instruction("lda").unwrap();
        assert_eq!(lda.forms.len(), 4);
        assert_eq!(lda.forms[0].opcode_6809, "86");
        assert_eq!(lda.forms[1].cycles_6809, "4");
        assert_eq!(lda.forms[1].cycles_6309, "3");
        assert_eq!(instruction("LDW").unwrap().on_6809, Avail::No);
        assert_eq!(
            instruction("INX").unwrap().on_6809,
            Avail::Pragma("6800compat")
        );
        assert!(instruction("RTS").unwrap().inherent);
    }

    #[test]
    fn flags_text() {
        assert_eq!(describe_flags("----**0-"), "N Z changed; V cleared");
        assert_eq!(describe_flags("--------"), "none changed");
        assert_eq!(
            describe_flags(instruction("CLRA").unwrap().flags),
            "N V C cleared; Z set"
        );
    }

    #[test]
    fn form_matching() {
        let lda = instruction("LDA").unwrap();
        assert!(lda.forms[3].matches(Cpu::M6809, &[0xA6, 0x84]));
        assert!(!lda.forms[0].matches(Cpu::M6809, &[0xA6, 0x84]));
        let ldy = instruction("LDY").unwrap();
        assert!(ldy.forms[0].matches(Cpu::M6809, &[0x10, 0x8E, 0, 1]));
    }

    #[test]
    fn line_help() {
        assert!(matches!(line_info("\tLDA\t#1").help, LineHelp::Instruction(i) if i.name == "LDA"));
        assert!(
            matches!(line_info("buf\trmb\t4").help, LineHelp::Directive(d, _) if d.names[0] == "RMB")
        );
        assert_eq!(line_info("* hi").help, LineHelp::Layout);
        assert_eq!(line_info("RTS").column1_keyword.as_deref(), Some("RTS"));
        assert_eq!(line_info("loop RTS").column1_keyword, None);
        let missing = |l: &str| line_info(l).missing_operand;
        assert_eq!(
            missing("\tdivq\t").as_deref(),
            Some("DIVQ needs an operand: #value, an address or indexed (n,X  ,X+  [n,Y] ...).")
        );
        assert_eq!(
            missing("\tBNE").as_deref(),
            Some("BNE needs an operand: a label to branch to.")
        );
        assert!(missing("\tPSHS").is_some());
        assert_eq!(missing("\tDIVQ\t#10"), None);
        assert_eq!(missing("\tRTS"), None);
        assert_eq!(missing("\tNOP\t; comment"), None);
        assert_eq!(missing("start"), None);
        match line_info("\tPRAGMA\t6309,nolist").help {
            LineHelp::Pragmas(p) => {
                assert_eq!(p.len(), 2);
                assert!(p[1].1.unwrap().contains("listing"));
            }
            other => panic!("{other:?}"),
        }
        assert!(matches!(line_info("\tprint\tmsg").help, LineHelp::Other(_)));
        assert!(takes_no_operand("rts") && takes_no_operand("ENDC") && !takes_no_operand("LDA"));
    }

    #[test]
    fn cpu_follows_pragma_lines() {
        let src = "\tNOP\n\tPRAGMA\t6309\n\tLDW\t#1\n\tOPT\t6809\n\tNOP\n";
        assert_eq!(cpu_at_line(src, 1, Cpu::M6809), (Cpu::M6809, None));
        assert_eq!(cpu_at_line(src, 3, Cpu::M6809), (Cpu::H6309, Some(2)));
        assert_eq!(cpu_at_line(src, 5, Cpu::H6309), (Cpu::M6809, Some(4)));
    }

    #[test]
    fn every_directive_name_is_unique() {
        let mut names: Vec<&str> = DIRECTIVES
            .iter()
            .flat_map(|d| d.names.iter().copied())
            .collect();
        let n = names.len();
        names.sort_unstable();
        names.dedup();
        assert_eq!(names.len(), n);
        for name in &names {
            assert!(instruction(name).is_none(), "{name} is also an instruction");
        }
    }
}
