"""Measure every instruction form with the real lwasm.exe.

Writes tools/lwasm_forms.json: for each mnemonic and addressing mode the
opcode bytes, the byte count and the cycle counts lwasm lists for the 6809
(`[n]`) and for a 6309 in native mode (`(n)`), plus which CPU / pragma the
mnemonic needs. lwasm is the oracle, so the help bar can never disagree with
the assembler the editor runs.

Usage: py tools/probe_lwasm.py [path\\to\\lwasm.exe]
"""

import json
import os
import re
import subprocess
import sys
import tempfile

LWASM = sys.argv[1] if len(sys.argv) > 1 else r"C:\Programs\lwtools\lwasm.exe"
HERE = os.path.dirname(os.path.abspath(__file__))

# Words that are directives (never probe them as instructions: END, ORG,
# MACRO ... would change the probe file itself).
DIRECTIVES = set(
    """align bsz dephase else emod end endc endif endm ends endsect endsection
    endstruct equ error export extdep extern external fcb fcc fcn fcs fcz fdb
    fdbs fill fqb fzb if ifdef ifeq ifge ifgt ifle iflt ifndef ifne ifopt ifp1
    ifp2 ifpragma ifstr import incl include includebin includestr macr macro mod
    nam name opt org os9 pag page phase pragma reorg rmb rmd rmq rmw sect
    section set setdp setstr spc struct ttl use warning zmb zmd zmq log break
    """.split()
)

# (mode name, operand used for the probe)
MODES = [
    ("inherent", ""),
    ("immediate", "#1"),
    ("direct", "<$10"),
    ("extended", ">$1234"),
    ("indexed", ",X"),
    ("relative", "*"),
    ("registers", "A,B"),
    ("stack", "CC"),
    ("mem-immediate direct", "#1,<$10"),
    ("mem-immediate extended", "#1,>$1234"),
    ("mem-immediate indexed", "#1,,X"),
    ("bit", "A,1,2,$10"),
    ("tfm r+,r+", "X+,Y+"),
    ("tfm r-,r-", "X-,Y-"),
    ("tfm r+,r", "X+,Y"),
    ("tfm r,r+", "X,Y+"),
]

CONFIGS = {
    "6809": ["-9"],
    "6309": ["-3"],
    "6809x": ["-9", "--pragma=6800compat,6809conv"],
    "6309x": ["-3", "--pragma=6800compat,6309conv"],
}


def candidates():
    data = open(LWASM, "rb").read()
    words = set()
    for m in re.finditer(rb"(?<![\x21-\x7e])([a-z][a-z0-9]{1,5})(?=\x00)", data):
        words.add(m.group(1).decode())
    return sorted(w for w in words if w not in DIRECTIVES)


LINE = re.compile(
    r"^([0-9A-F]{4}| {4}) ([0-9A-F]*)\s*\(\s*[^)]*\):(\d{5}) ([\[(][^\])]*[\])])?"
)


def run(lines, args):
    """Assemble `lines`, dropping lines with errors until it assembles.
    Returns {line index: (bytes hex, cycles text)}."""
    keep = list(range(len(lines)))
    with tempfile.TemporaryDirectory() as tmp:
        src = os.path.join(tmp, "p.asm")
        lst = os.path.join(tmp, "p.lst")
        for _ in range(20):
            body = " opt cd\n" + "".join(f" {lines[i]}\n" for i in keep)
            open(src, "w").write(body)
            p = subprocess.run(
                [LWASM, *args, "--tabs=0", f"--list={lst}", "-o", "NUL", src],
                capture_output=True,
                text=True,
            )
            if p.returncode == 0:
                break
            bad = {int(n) for n in re.findall(r"p\.asm\((\d+)\) : ERROR", p.stderr)}
            if not bad:
                raise SystemExit(p.stderr)
            keep = [i for n, i in enumerate(keep, start=2) if n not in bad]
        else:
            raise SystemExit("did not converge")
        out = {}
        rows = open(lst).read().splitlines()
        current = None
        for row in rows:
            m = LINE.match(row)
            if m:
                n = int(m.group(3))
                current = keep[n - 2] if n >= 2 else None
                if current is not None:
                    out[current] = [m.group(2), (m.group(4) or "")]
            elif current is not None and re.match(r"^ {5}[0-9A-F]+\s*$", row):
                out[current][0] += row.strip()
        return out


def main():
    words = candidates()
    probes = [(w, mode, f"{w} {op}".strip()) for w in words for mode, op in MODES]
    lines = [p[2] for p in probes]
    results = {name: run(lines, args) for name, args in CONFIGS.items()}
    table = {}
    for index, (word, mode, _) in enumerate(probes):
        found = {name: r.get(index) for name, r in results.items()}
        if not any(found.values()):
            continue
        entry = table.setdefault(word.upper(), {"forms": []})
        any_hit = next(v for v in found.values() if v)
        form = {
            "mode": mode,
            "hex": any_hit[0],
            "c6809": (found["6809"] or found["6809x"] or [None, None])[1],
            "c6309": (found["6309"] or found["6309x"] or [None, None])[1],
            "in": [name for name, v in found.items() if v],
            "hex_by": {name: v[0] for name, v in found.items() if v},
        }
        # The same bytes in every configuration it assembles in?
        form["same_bytes"] = len({v[0] for v in found.values() if v}) == 1
        entry["forms"].append(form)
    json.dump(table, open(os.path.join(HERE, "lwasm_forms.json"), "w"), indent=1)
    print(len(table), "mnemonics")


if __name__ == "__main__":
    main()
