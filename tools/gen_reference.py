"""Generate src/reference_data.rs (instruction help-bar data).

Inputs:
  tools/lwasm_forms.json  - forms measured with lwasm.exe (tools/probe_lwasm.py)
  the 6x09 Instruction Sets PDF (Darren Atkinson, 2009) for the one-line
  summary of each instruction and which condition-code flags it changes.

Usage: py tools/gen_reference.py [path\\to\\6x09_Instruction_Sets.pdf]
Needs pdftotext on PATH (Git for Windows / MSYS2 mingw64 has it).
"""

import json
import os
import re
import subprocess
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.dirname(HERE)
PDF = sys.argv[1] if len(sys.argv) > 1 else r"D:\DEV\6809\6x09_Instruction_Sets.pdf"

# 6800 compatibility instructions (pragma 6800compat); lwasm turns each into
# 6809 code. Summaries written from the Motorola 6800 instruction set.
COMPAT_6800 = {
    "ABA": "Add B to A (6800: ABA; assembled as PSHS B / ADDA ,S+)",
    "CBA": "Compare A with B (6800: CBA; assembled as PSHS B / CMPA ,S+)",
    "CLC": "Clear the Carry flag (ANDCC #$FE)",
    "CLI": "Clear the IRQ mask, enabling IRQ (ANDCC #$EF)",
    "CLV": "Clear the Overflow flag (ANDCC #$FD)",
    "CPX": "Compare X with memory (6800 name for CMPX)",
    "DES": "Decrement the stack pointer S (LEAS -1,S)",
    "DEX": "Decrement X (LEAX -1,X; sets Z only)",
    "DEY": "Decrement Y (LEAY -1,Y; sets Z only)",
    "INS": "Increment the stack pointer S (LEAS 1,S)",
    "INX": "Increment X (LEAX 1,X; sets Z only)",
    "INY": "Increment Y (LEAY 1,Y; sets Z only)",
    "SBA": "Subtract B from A (6800: SBA; assembled as PSHS B / SUBA ,S+)",
    "SEC": "Set the Carry flag (ORCC #$01)",
    "SEI": "Set the IRQ mask, disabling IRQ (ORCC #$10)",
    "SEV": "Set the Overflow flag (ORCC #$02)",
    "TAB": "Transfer A to B and set N, Z (TFR A,B / TSTB)",
    "TAP": "Transfer A to the CC register (TFR A,CC)",
    "TBA": "Transfer B to A and set N, Z (TFR B,A / TSTA)",
    "TPA": "Transfer the CC register to A (TFR CC,A)",
    "TSX": "Transfer S to X (TFR S,X)",
    "TXS": "Transfer X to S (TFR X,S)",
    "WAI": "Wait for interrupt (CWAI #$FF)",
}

# Other mnemonics the PDF does not cover.
EXTRA = {
    "CLF": "Clear the FIRQ mask, enabling FIRQ (ANDCC #$BF)",
    "CLIF": "Clear the IRQ and FIRQ masks (ANDCC #$AF)",
    "SEF": "Set the FIRQ mask, disabling FIRQ (ORCC #$40)",
    "SEIF": "Set the IRQ and FIRQ masks (ORCC #$50)",
    "HCF": "Halt and catch fire: undocumented 6809 opcode $14 (test mode, needs a reset)",
    "RESET": "Undocumented 6809 opcode $3E: behaves like a reset (reads the reset vector)",
    "RHF": "Undocumented 6809 opcode: halt and catch fire variant",
    "DTB": "Undocumented: debug trap B",
    "DTS": "Undocumented: debug trap S",
    "MSG": "Emulator extension",
    "COPY": "Block copy X+,Y+ (another name for TFM r+,r+)",
    "COPY-": "Block copy r-,r- (another name for TFM r-,r-)",
    "IMP": "Implode: block fill r+,r (another name for TFM r+,r)",
    "EXP": "Expand: block fill r,r+ (another name for TFM r,r+)",
    "EXPAND": "Expand: block fill r,r+ (another name for TFM r,r+)",
    "TFRP": "Block transfer r+,r+ (another name for TFM r+,r+)",
    "TFRM": "Block transfer r-,r- (another name for TFM r-,r-)",
    "TFRS": "Block transfer r+,r (another name for TFM r+,r)",
    "TFRR": "Block transfer r,r+ (another name for TFM r,r+)",
}

# Convenience instructions (pragma 6809conv / 6309conv), from the lwasm
# manual section 3.11.
CONVENIENCE = set("ASRD CLRD COMD LSLD LSRD NEGD TSTD ASRQ CLRQ COMQ LSLE LSLF LSLQ LSRQ NEGE NEGF NEGW NEGQ TSTQ".split())

# Corrections where the PDF text is not machine-readable enough (missing
# page for ROR, flag paragraphs written in prose) or names several mnemonics.
SUMMARY_FIX = {
    "ROR": "Rotate 8-Bit Accumulator or Memory Byte Right through Carry",
    "RORA": "Rotate 8-Bit Accumulator or Memory Byte Right through Carry",
    "RORB": "Rotate 8-Bit Accumulator or Memory Byte Right through Carry",
    "STE": "Store 8-Bit Accumulator to Memory",
    "STF": "Store 8-Bit Accumulator to Memory",
    "SWI2": "Software Interrupt 2 (vector $FFF4; does not mask IRQ/FIRQ)",
    "SWI3": "Software Interrupt 3 (vector $FFF2; does not mask IRQ/FIRQ)",
    "SWI": "Software Interrupt (vector $FFFA; masks IRQ and FIRQ)",
    "ASRQ": "Arithmetic shift right of Q (convenience instruction, pragma 6309conv)",
    "CLRQ": "Clear Q (convenience instruction, pragma 6309conv)",
    "COMQ": "Complement Q (convenience instruction, pragma 6309conv)",
    "LSLE": "Logical shift left of E (convenience instruction, pragma 6309conv)",
    "LSLF": "Logical shift left of F (convenience instruction, pragma 6309conv)",
    "LSLQ": "Logical shift left of Q (convenience instruction, pragma 6309conv)",
    "LSRQ": "Logical shift right of Q (convenience instruction, pragma 6309conv)",
    "NEGE": "Negate E (convenience instruction, pragma 6309conv)",
    "NEGF": "Negate F (convenience instruction, pragma 6309conv)",
    "NEGW": "Negate W (convenience instruction, pragma 6309conv)",
    "NEGQ": "Negate Q (convenience instruction, pragma 6309conv)",
    "TSTQ": "Test Q (convenience instruction, pragma 6309conv)",
}
NO_FLAGS = "--------"
FLAG_FIX = {
    "ANDCC": "********", "ORCC": "********", "CWAI": "********", "RTI": "********",
    "LEAX": "-----*--", "LEAY": "-----*--", "LEAS": NO_FLAGS, "LEAU": NO_FLAGS,
    "INX": "-----*--", "DEX": "-----*--", "INY": "-----*--", "DEY": "-----*--",
    "INS": NO_FLAGS, "DES": NO_FLAGS,
    "SWI": "11-1----", "SWI2": "1-------", "SWI3": "1-------",
    "ROR": "----**-*", "RORA": "----**-*", "RORB": "----**-*",
    "STE": "----**0-", "STF": "----**0-",
    "BITMD": "-----*--",
    "CLC": "-------0", "SEC": "-------1", "CLV": "------0-", "SEV": "------1-",
    "CLI": "---0----", "SEI": "---1----", "CLF": "-0------", "SEF": "-1------",
    "CLIF": "-0-0----", "SEIF": "-1-1----", "TAP": "********", "WAI": "********",
    "ABA": "--*-****", "SBA": "----****", "CBA": "----****",
    "TAB": "----**0-", "TBA": "----**0-",
}
for _n in ("LBRA LBSR LBRN BRA BRN BGE BGT BSR JMP JSR NOP RTS SYNC EXG TFR PSHS PSHU PULS PULU "
           "PSHSW PSHUW PULSW PULUW TFM COPY IMP EXP EXPAND TFRP TFRM TFRS TFRR BAND BIAND BOR BIOR "
           "BEOR BIEOR LDBT STBT LDMD TSX TXS TPA ABX HCF RHF RESET").split():
    FLAG_FIX.setdefault(_n, NO_FLAGS)
DROP = {"MSG", "DTB", "DTS"}

MODE_ORDER = [
    "inherent", "immediate", "direct", "extended", "indexed", "relative",
    "registers", "stack", "mem-immediate direct", "mem-immediate extended",
    "mem-immediate indexed", "bit", "tfm r+,r+", "tfm r-,r-", "tfm r+,r", "tfm r,r+",
]
MODE_RUST = {
    "inherent": "Inherent", "immediate": "Immediate", "direct": "Direct",
    "extended": "Extended", "indexed": "Indexed", "relative": "Relative",
    "registers": "Registers", "stack": "Stack",
    "mem-immediate direct": "MemDirect", "mem-immediate extended": "MemExtended",
    "mem-immediate indexed": "MemIndexed", "bit": "Bit",
    "tfm r+,r+": "TfmPlusPlus", "tfm r-,r-": "TfmMinusMinus",
    "tfm r+,r": "TfmPlusNone", "tfm r,r+": "TfmNonePlus",
}


def pdf_pages():
    out = subprocess.run(["pdftotext", "-layout", PDF, "-"], capture_output=True)
    text = out.stdout.decode("utf-8", "replace").replace("\r", "")
    return text.split("\f")


FLAG_NAMES = "EFHINZVC"
FLAG_WORDS = {
    "E": "Entire", "F": "FIRQ", "H": "Half", "I": "IRQ", "N": "Negative",
    "Z": "Zero", "V": "Overflow", "C": "Carry",
}


def flag_state(sentence):
    s = sentence.lower()
    if "not affected" in s:
        return "-"
    if "undefined" in s:
        return "?"
    if re.search(r"always (be )?cleared|is cleared\.|cleared by (this|these)", s) and " if " not in s:
        return "0"
    if re.search(r"always (be )?set|is set\.", s) and " if " not in s and "equal" not in s:
        return "1"
    return "*"


def parse_pages(pages):
    """[(title, summary, words in the header area, flags or None)]"""
    entries = []
    for page in pages:
        lines = page.split("\n")
        nonblank = [l.strip() for l in lines if l.strip()]
        if len(nonblank) < 3:
            continue
        title = nonblank[0]
        if not re.match(r"^[A-Z][A-Z0-9]*( \([^)]*\))?(\s{2,}6[38]09 (ONLY|IMPLEMENTATION))?$", title):
            continue
        summary = nonblank[1]
        body = "\n".join(lines)
        head = body.split("EFH I NZVC")[0]
        words = set(re.findall(r"\b[A-Z][A-Z0-9]{1,6}\b", head))
        rest = body.split("EFH I NZVC", 1)[1] if "EFH I NZVC" in body else ""
        flags = None
        joined = re.sub(r"\s+", " ", rest)
        if re.search(r"(none of the condition code flags are affected|condition code flags are not affected|does not affect any (of the )?(condition code )?flags)", joined, re.I):
            flags = "--------"
        found = {}
        for letter in FLAG_NAMES:
            m = re.search(r"(?:^|\s)" + letter + r" The " + FLAG_WORDS[letter] + r"[^.]*\.", joined)
            if m:
                found[letter] = flag_state(m.group(0))
        if found:
            flags = "".join(found.get(l, "-") for l in FLAG_NAMES)
            # Mentioned in "All other flags are not affected"-style pages only
            # by name: unlisted letters stay "-".
        entries.append((title, summary, words, flags))
    return entries


def tidy_cycles(raw, mode):
    if not raw:
        return ""
    c = raw.strip("[]()")
    if mode in ("indexed", "mem-immediate indexed"):
        return c.split("+")[0] + "+"
    if mode == "stack":
        return c.split("+")[0] + "+"
    if mode.startswith("tfm") or mode == "tfm":
        return c.split("+")[0] + "+3n"
    return c


def main():
    forms = json.load(open(os.path.join(HERE, "lwasm_forms.json")))
    entries = parse_pages(pdf_pages())
    out = []
    unmapped = []
    for name in sorted(forms):
        if name in DROP:
            continue
        fl = forms[name]["forms"]
        by_mode = {f["mode"]: f for f in fl}
        # Inherent instructions ignore the operand field: one form only.
        if "inherent" in by_mode:
            keep = ["inherent"]
        elif "stack" in by_mode:
            keep = ["stack"]
        elif "relative" in by_mode and not any(
            m in by_mode and by_mode[m]["hex"][:2] == by_mode["relative"]["hex"][:2]
            for m in ("direct", "extended")
        ) and "indexed" not in by_mode:
            keep = ["relative"]
        else:
            keep = [m for m in MODE_ORDER if m in by_mode and m != "relative"]
        rows = []
        for mode in keep:
            f = by_mode[mode]
            per_cpu = []
            for cpu in ("6809", "6309"):
                hexs = f["hex_by"].get(cpu) or f["hex_by"].get(cpu + "x") or ""
                size = len(hexs) // 2
                if not hexs:
                    per_cpu.append(("", ""))
                    continue
                if mode == "inherent":
                    opcode = hexs  # the whole instruction (or sequence)
                else:
                    opcode_len = 2 if hexs[:2] in ("10", "11") and size >= 2 else 1
                    opcode = hexs[: opcode_len * 2]
                plus = "+" if mode in ("indexed", "mem-immediate indexed") else ""
                per_cpu.append((opcode, f"{size}{plus}"))
            cyc_mode = mode
            if mode == "registers" and per_cpu[1][0] in ("1138", "1139", "113A", "113B"):
                cyc_mode = "tfm"
            rows.append(
                (MODE_RUST[mode], per_cpu[0], per_cpu[1],
                 tidy_cycles(f["c6809"], cyc_mode), tidy_cycles(f["c6309"], cyc_mode))
            )
        ins = set(by_mode[keep[0]]["in"])

        def avail(cpu):
            if cpu in ins:
                return "Native"
            if cpu + "x" in ins:
                return "Pragma(\"6800compat\")" if name in COMPAT_6800 else f"Pragma(\"{cpu}conv\")"
            return "No"

        summary, flags = None, None
        if name in COMPAT_6800:
            summary = COMPAT_6800[name]
        elif name in EXTRA:
            summary = EXTRA[name]
        # Prefer a page whose title is the mnemonic itself (the "(memory)"
        # page for CLR/COM/... with an operand), then any page naming it in
        # its header area.
        titled = [e for e in entries if e[0].split()[0] == name]
        page = None
        if titled:
            want = "(accumulator)" if keep[0] == "inherent" else "(memory)"
            page = next((e for e in titled if want in e[0]), titled[0])
        if page is None:
            page = next((e for e in entries if name in e[2]), None)
        if page is not None:
            if summary is None:
                summary = page[1]
            flags = page[3]
        summary = SUMMARY_FIX.get(name, summary)
        flags = FLAG_FIX.get(name, flags)
        if not summary:
            unmapped.append(name)
            summary = ""
        out.append((name, summary, flags or "", avail("6809"), avail("6309"), keep[0] == "inherent", rows))
    if unmapped:
        print("no summary:", unmapped, file=sys.stderr)

    def q(s):
        return json.dumps(s)

    lines = [
        "// @generated by tools/gen_reference.py from lwasm.exe measurements",
        "// (tools/lwasm_forms.json) and the 6x09 Instruction Sets reference",
        "// (Darren Atkinson, 2009). Do not edit by hand; rerun the tools.",
        "",
        "use super::{Avail::*, Form, Instruction, Mode::*};",
        "",
        "pub static INSTRUCTIONS: &[Instruction] = &[",
    ]
    for name, summary, flags, a9, a3, inherent, rows in out:
        lines.append("    Instruction {")
        lines.append(f"        name: {q(name)},")
        lines.append(f"        summary: {q(summary)},")
        lines.append(f"        flags: {q(flags)},")
        lines.append(f"        on_6809: {a9},")
        lines.append(f"        on_6309: {a3},")
        lines.append(f"        inherent: {'true' if inherent else 'false'},")
        lines.append("        forms: &[")
        for mode, (op9, b9), (op3, b3), c9, c3 in rows:
            lines.append(
                f"            Form {{ mode: {mode}, opcode_6809: {q(op9)}, bytes_6809: {q(b9)}, cycles_6809: {q(c9)}, "
                f"opcode_6309: {q(op3)}, bytes_6309: {q(b3)}, cycles_6309: {q(c3)} }},"
            )
        lines.append("        ],")
        lines.append("    },")
    lines.append("];")
    path = os.path.join(ROOT, "src", "reference_data.rs")
    open(path, "w", newline="\n").write("\n".join(lines) + "\n")
    print(f"wrote {path}: {len(out)} instructions")


if __name__ == "__main__":
    main()
