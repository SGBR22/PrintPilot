#!/usr/bin/env python3
"""Detects names that belong to the pre-redesign (v0.4) UI.

The redesign must not look like the old interface (docs/plans/UI_REBRAND_PLAN.md, 4.6).
`scripts/legacy_names.txt` is a frozen list of CSS classes and custom properties that
were defined by `cockpit.css` / `workshop.css`. Generic Tailwind utilities are excluded
on purpose, so only names specific to the old design are matched.

Usage:
  python scripts/verify_legacy_names.py            # report counts per file (exit 0)
  python scripts/verify_legacy_names.py --strict   # exit 1 on any match (stage 9+ gate)
  python scripts/verify_legacy_names.py --freeze   # regenerate legacy_names.txt from the old CSS
"""
from __future__ import annotations

import re
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
STATIC = ROOT / "src" / "print_pilot" / "static"
LIST_FILE = Path(__file__).resolve().parent / "legacy_names.txt"
LEGACY_CSS = [STATIC / "css" / "cockpit.css", STATIC / "css" / "workshop.css"]
SKIP_FILES = {p.resolve() for p in LEGACY_CSS} | {(STATIC / "css" / "tailwind.css").resolve()}
SCAN_SUFFIXES = {".html", ".js", ".css", ".svg"}
SCAN_SKIP_DIRS = {"vendor", "fonts"}
GENERIC = {"active", "hidden", "dark", "is", "open", "show", "tab", "text", "font", "form", "data"}


def _strip_blocks(css: str) -> str:
    css = re.sub(r"/\*.*?\*/", "", css, flags=re.S)
    previous = None
    while previous != css:  # remove declaration bodies; selectors of nested at-rules stay
        previous = css
        css = re.sub(r"\{[^{}]*\}", "{}", css)
    return css


def freeze() -> None:
    classes: set[str] = set()
    variables: set[str] = set()
    for path in LEGACY_CSS:
        text = path.read_text(encoding="utf-8")
        classes.update(re.findall(r"\.([A-Za-z_][\w-]*)", _strip_blocks(text)))
        variables.update(re.findall(r"(--[\w-]+)\s*:", re.sub(r"/\*.*?\*/", "", text, flags=re.S)))
    tailwind = (STATIC / "css" / "tailwind.css").read_text(encoding="utf-8")
    tailwind_classes = {m.replace("\\", "") for m in re.findall(r"\.((?:[\w-]|\\.)+)", tailwind)}
    classes = {c for c in classes if c not in tailwind_classes and c not in GENERIC}
    lines = ["# classes"] + sorted(classes) + ["# variables"] + sorted(variables)
    LIST_FILE.write_text("\n".join(lines) + "\n", encoding="utf-8")
    print(f"Frozen {len(classes)} classes and {len(variables)} variables to {LIST_FILE.name}")


def load() -> tuple[set[str], set[str]]:
    classes: set[str] = set()
    variables: set[str] = set()
    target = classes
    for line in LIST_FILE.read_text(encoding="utf-8").splitlines():
        if line == "# classes":
            target = classes
        elif line == "# variables":
            target = variables
        elif line.strip():
            target.add(line.strip())
    return classes, variables


def scan() -> dict[str, list[str]]:
    classes, variables = load()
    class_re = re.compile(r"(?<![\w-])(" + "|".join(re.escape(c) for c in sorted(classes, key=len, reverse=True)) + r")(?![\w-])")
    var_re = re.compile("(" + "|".join(re.escape(v) for v in sorted(variables, key=len, reverse=True)) + r")(?![\w-])")
    hits: dict[str, list[str]] = {}
    for path in STATIC.rglob("*"):
        if (not path.is_file() or path.suffix not in SCAN_SUFFIXES or path.resolve() in SKIP_FILES
                or any(part in SCAN_SKIP_DIRS for part in path.relative_to(STATIC).parts)):
            continue
        text = path.read_text(encoding="utf-8", errors="ignore")
        found = set(var_re.findall(text))
        # classes only count where they are used as class tokens (class="...", classList, selectors)
        for chunk in re.findall(r"class(?:Name)?\s*=\s*[\"']([^\"']*)[\"']|classList\.\w+\(([^)]*)\)|querySelector(?:All)?\(([^)]*)\)", text):
            found.update(class_re.findall(" ".join(chunk)))
        if found:
            hits[str(path.relative_to(ROOT)).replace("\\", "/")] = sorted(found)
    return hits


def main(argv: list[str]) -> int:
    if "--freeze" in argv:
        freeze()
        return 0
    hits = scan()
    total = sum(len(v) for v in hits.values())
    for file, names in sorted(hits.items()):
        print(f"{file}: {len(names)} legacy names (e.g. {', '.join(names[:5])})")
    print(f"Total legacy name occurrences (unique per file): {total}")
    if "--strict" in argv and total:
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
