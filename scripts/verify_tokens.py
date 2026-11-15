#!/usr/bin/env python3
"""Checks WCAG contrast of the design tokens in static/css/tokens.css (both themes).

Called manually and by CI/acceptance (docs/plans/UI_REBRAND_PLAN.md, section 11, item 2).
Reads only tokens.css; writes nothing. Exit code 1 when any pair is below its threshold.

Thresholds: text >= 4.5:1, UI boundaries / focus indicators / icons >= 3:1.
Translucent "soft" backgrounds are blended over the surface before measuring.
"""
from __future__ import annotations

import re
import sys
from pathlib import Path

TOKENS = Path(__file__).resolve().parent.parent / "src" / "print_pilot" / "static" / "css" / "tokens.css"
Color = tuple[float, float, float, float]  # r, g, b in 0..255, alpha 0..1


def parse_color(value: str) -> Color:
    value = value.strip()
    if value.startswith("#"):
        h = value[1:]
        if len(h) == 3:
            h = "".join(c * 2 for c in h)
        return (int(h[0:2], 16), int(h[2:4], 16), int(h[4:6], 16), 1.0)
    m = re.fullmatch(r"rgba?\(([^)]+)\)", value)
    if m:
        parts = [p.strip() for p in m.group(1).split(",")]
        a = float(parts[3]) if len(parts) > 3 else 1.0
        return (float(parts[0]), float(parts[1]), float(parts[2]), a)
    raise ValueError(f"unsupported color: {value}")


def blend(top: Color, bottom: Color) -> Color:
    a = top[3]
    return tuple(top[i] * a + bottom[i] * (1 - a) for i in range(3)) + (1.0,)  # type: ignore[return-value]


def luminance(c: Color) -> float:
    def channel(v: float) -> float:
        v /= 255
        return v / 12.92 if v <= 0.03928 else ((v + 0.055) / 1.055) ** 2.4
    return 0.2126 * channel(c[0]) + 0.7152 * channel(c[1]) + 0.0722 * channel(c[2])


def ratio(fg: Color, bg: Color) -> float:
    hi, lo = sorted((luminance(fg), luminance(bg)), reverse=True)
    return (hi + 0.05) / (lo + 0.05)


def block(css: str, selector: str) -> dict[str, str]:
    m = re.search(re.escape(selector) + r"\s*\{(.*?)\n\}", css, re.S)
    if not m:
        raise SystemExit(f"selector not found in tokens.css: {selector}")
    return dict(re.findall(r"(--pp-[\w-]+)\s*:\s*([^;]+);", m.group(1)))


def themes() -> dict[str, dict[str, Color]]:
    css = re.sub(r"/\*.*?\*/", "", TOKENS.read_text(encoding="utf-8"), flags=re.S)
    light = block(css, ":root")
    dark = {**light, **block(css, "html.dark")}
    result = {}
    for name, raw in (("light", light), ("dark", dark)):
        result[name] = {k: parse_color(v) for k, v in raw.items() if re.match(r"^(#|rgba?\()", v.strip())}
    return result


TEXT_ON_SURFACES = ["--pp-bg", "--pp-surface", "--pp-raised", "--pp-sunken"]
TEXT_TOKENS = ["--pp-text", "--pp-text-muted", "--pp-text-subtle", "--pp-accent-text"]
STATUS = ["ok", "warn", "danger", "info"]


def checks(t: dict[str, Color]) -> list[tuple[str, float, float]]:
    out: list[tuple[str, float, float]] = []
    surface = t["--pp-surface"]
    for fg in TEXT_TOKENS:
        for bg in TEXT_ON_SURFACES:
            out.append((f"{fg} on {bg}", ratio(blend(t[fg], t[bg]), t[bg]), 4.5))
    for s in STATUS:
        fg = t[f"--pp-{s}"]
        for bg_name in ("--pp-surface", "--pp-raised", "--pp-bg"):
            out.append((f"--pp-{s} text on {bg_name}", ratio(fg, t[bg_name]), 4.5))
        soft = blend(t[f"--pp-{s}-soft"], surface)
        out.append((f"--pp-{s} text on --pp-{s}-soft over surface", ratio(fg, soft), 4.5))
        out.append((f"--pp-{s} icon vs surface", ratio(fg, surface), 3.0))
    out.append(("--pp-accent-text on --pp-accent-soft over surface", ratio(t["--pp-accent-text"], blend(t["--pp-accent-soft"], surface)), 4.5))
    out.append(("--pp-on-accent on --pp-accent (button text)", ratio(t["--pp-on-accent"], t["--pp-accent"]), 4.5))
    out.append(("--pp-on-accent on --pp-accent-hover (button text)", ratio(t["--pp-on-accent"], t["--pp-accent-hover"]), 4.5))
    out.append(("--pp-accent fill vs surface (UI boundary)", ratio(t["--pp-accent"], surface), 3.0))
    out.append(("--pp-border-strong vs surface (control border)", ratio(t["--pp-border-strong"], surface), 3.0))
    out.append(("--pp-border-strong vs bg (control border)", ratio(t["--pp-border-strong"], t["--pp-bg"]), 3.0))
    out.append(("--pp-focus-ring vs surface", ratio(t["--pp-focus-ring"], surface), 3.0))
    out.append(("--pp-focus-ring vs bg", ratio(t["--pp-focus-ring"], t["--pp-bg"]), 3.0))
    return out


def main() -> int:
    failures = 0
    for name, tokens in themes().items():
        print(f"== {name} theme")
        for label, value, minimum in checks(tokens):
            ok = value >= minimum
            failures += not ok
            print(f"{'PASS' if ok else 'FAIL'}  {value:5.2f} (min {minimum})  {label}")
    print(f"\n{failures} failing pair(s)")
    return 1 if failures else 0


if __name__ == "__main__":
    sys.exit(main())
