#!/usr/bin/env python3
"""Генерация визуальных ассетов PrintPilot Studio (стилистика Nothing).

Скрипт детерминированно рисует:
  * иконку приложения 1024×1024 (src-tauri/icons/source.png, docs/icon.png);
  * картинки установщика NSIS (header 150×57, sidebar 164×314, BMP);
  * обложку Social Preview 1280×640 (docs/social-preview.png).

Иконки меньших размеров, .ico и .icns создаёт штатная команда:
    npx tauri icon src-tauri/icons/source.png --output src-tauri/icons

Требования: Python 3.11+ и Pillow.
    python scripts/generate-assets.py
"""

from __future__ import annotations

import math
from pathlib import Path

from PIL import Image, ImageDraw, ImageFont

ROOT = Path(__file__).resolve().parent.parent
ICONS_DIR = ROOT / "src-tauri" / "icons"
DOCS_DIR = ROOT / "docs"

INK = (10, 10, 10, 255)
PAPER = (242, 242, 240, 255)
ACCENT = (215, 25, 33, 255)
MUTED = (141, 141, 137, 255)
GRID = (242, 242, 240, 28)

FONT_SEMIBOLD = Path("C:/Windows/Fonts/seguisb.ttf")
FONT_REGULAR = Path("C:/Windows/Fonts/segoeui.ttf")
FONT_MONO = Path("C:/Windows/Fonts/consola.ttf")


def font(path: Path, size: int) -> ImageFont.FreeTypeFont:
    """Шрифт с разумным фолбэком, чтобы скрипт не падал на чужой системе."""
    try:
        return ImageFont.truetype(str(path), size)
    except OSError:
        return ImageFont.load_default(size=size)


def draw_wordmark(
    draw: ImageDraw.ImageDraw,
    xy: tuple[int, int],
    size: int,
    *,
    color: tuple[int, int, int, int] = PAPER,
    tracking: float = 0.32,
) -> None:
    """Моно-подпись с разрядкой: используется в иконке-подписи и Social Preview."""
    tracking_px = int(size * tracking)
    cursor = xy[0]
    letter_font = font(FONT_MONO, size)
    for char in "STUDIO":
        draw.text((cursor, xy[1]), char, font=letter_font, fill=color)
        cursor += int(draw.textlength(char, font=letter_font)) + tracking_px


def draw_tracked(
    draw: ImageDraw.ImageDraw,
    xy: tuple[int, int],
    text: str,
    text_font: ImageFont.FreeTypeFont,
    fill: tuple[int, int, int, int],
    tracking: float,
) -> int:
    """Текст с разрядкой; возвращает итоговую ширину в пикселях."""
    cursor = xy[0]
    tracking_px = int(text_font.size * tracking)
    for char in text:
        draw.text((cursor, xy[1]), char, font=text_font, fill=fill)
        cursor += int(draw.textlength(char, font=text_font)) + tracking_px
    return cursor - xy[0]


def tracked_width(
    draw: ImageDraw.ImageDraw,
    text: str,
    text_font: ImageFont.FreeTypeFont,
    tracking: float,
) -> int:
    """Ширина строки с разрядкой (для центрирования плашек)."""
    tracking_px = int(text_font.size * tracking)
    return sum(int(draw.textlength(char, font=text_font)) + tracking_px for char in text) - tracking_px


def draw_dot_grid(
    draw: ImageDraw.ImageDraw,
    box: tuple[int, int, int, int],
    *,
    step: int = 22,
    radius: int = 1,
    color: tuple[int, int, int, int] = GRID,
) -> None:
    """Точечная сетка — базовый приём визуального языка Nothing."""
    left, top, right, bottom = box
    for y in range(top, bottom, step):
        for x in range(left, right, step):
            draw.ellipse((x - radius, y - radius, x + radius, y + radius), fill=color)


def draw_mark(draw: ImageDraw.ImageDraw, center: tuple[float, float], scale: float) -> None:
    """Знак продукта: катушка (кольцо) + сопло-капля (акцент) + слой (линия).

    `scale` = диаметр знака в пикселях; все элементы пропорциональны,
    поэтому знак одинаково читается от 16 px до 1024 px.
    """
    cx, cy = center
    outer = scale
    ring_width = max(scale * 0.105, 1.0)
    radius = outer / 2

    # Кольцо катушки с разрывом снизу: филамент уходит к линии слоя.
    draw.arc(
        (cx - radius, cy - radius, cx + radius, cy + radius),
        start=110,
        end=430,
        fill=PAPER,
        width=int(round(ring_width)),
    )

    # Акцентная капля в центре (филамент).
    drop = radius * 0.42
    draw.ellipse((cx - drop, cy - drop, cx + drop, cy + drop), fill=ACCENT)

    # Линия слоя под катушкой — читается как «стол печати».
    line_half = radius * 0.64
    line_y = cy + radius + ring_width * 1.35
    line_thickness = max(scale * 0.07, 1.0)
    draw.rounded_rectangle(
        (
            cx - line_half,
            line_y - line_thickness / 2,
            cx + line_half,
            line_y + line_thickness / 2,
        ),
        radius=line_thickness / 2,
        fill=PAPER,
    )


def build_icon(size: int = 1024) -> Image.Image:
    """Иконка приложения: чёрный squircle, знак по центру, прозрачные поля."""
    ss = 4  # суперсэмплинг для чистых краёв
    canvas = size * ss
    image = Image.new("RGBA", (canvas, canvas), (0, 0, 0, 0))
    draw = ImageDraw.Draw(image)

    margin = canvas * 0.045
    draw.rounded_rectangle(
        (margin, margin, canvas - margin, canvas - margin),
        radius=canvas * 0.235,
        fill=INK,
    )

    # Знак занимает ~52% площади иконки, линия слоя остаётся внутри squircle.
    mark_diameter = canvas * 0.44
    draw_mark(draw, (canvas / 2, canvas * 0.45), mark_diameter)

    return image.resize((size, size), Image.LANCZOS)


def build_nsis_header() -> Image.Image:
    """Шапка установщика NSIS: 150×57, белый фон, знак и название."""
    image = Image.new("RGB", (150, 57), PAPER[:3])
    draw = ImageDraw.Draw(image)

    mark = Image.new("RGBA", (57, 57), (0, 0, 0, 0))
    mark_draw = ImageDraw.Draw(mark)
    mark_draw.rounded_rectangle((0, 0, 56, 56), radius=13, fill=INK)
    draw_mark(mark_draw, (28, 26.5), 26)
    image.paste(mark, (4, 0), mark)

    draw.text((66, 13), "PrintPilot", font=font(FONT_SEMIBOLD, 13), fill=INK[:3])
    draw.text((66, 30), "STUDIO", font=font(FONT_MONO, 7), fill=MUTED[:3])
    draw.rectangle((4, 54, 146, 55), fill=ACCENT[:3])
    return image


def build_nsis_sidebar(version: str) -> Image.Image:
    """Боковая панель установщика NSIS: 164×314, точечная сетка только сверху."""
    image = Image.new("RGB", (164, 314), PAPER[:3])
    draw = ImageDraw.Draw(image)
    draw_dot_grid(draw, (0, 0, 164, 128), step=16, radius=1, color=(10, 10, 10, 16))

    mark = Image.new("RGBA", (88, 88), (0, 0, 0, 0))
    mark_draw = ImageDraw.Draw(mark)
    mark_draw.rounded_rectangle((0, 0, 87, 87), radius=20, fill=INK)
    draw_mark(mark_draw, (44, 40), 40)
    image.paste(mark, (20, 24), mark)
    draw.rectangle((0, 128, 164, 129), fill=(10, 10, 10, 26))

    draw.text((20, 152), "PrintPilot", font=font(FONT_SEMIBOLD, 20), fill=INK[:3])
    draw.text((20, 180), "STUDIO", font=font(FONT_MONO, 10), fill=MUTED[:3])
    draw.rectangle((20, 204, 68, 206), fill=ACCENT[:3])

    draw.text((20, 232), "Локально.", font=font(FONT_REGULAR, 11), fill=MUTED[:3])
    draw.text((20, 248), "Без облака.", font=font(FONT_REGULAR, 11), fill=MUTED[:3])
    draw.text((20, 286), f"v{version}", font=font(FONT_MONO, 9), fill=MUTED[:3])
    return image


def build_social_preview(version: str) -> Image.Image:
    """Обложка Social Preview 1280×640 в стилистике приложения."""
    width, height = 1280, 640
    image = Image.new("RGB", (width, height), INK[:3])
    draw = ImageDraw.Draw(image)
    draw_dot_grid(draw, (0, 0, width, height), step=32, radius=1, color=(242, 242, 240, 16))

    icon = build_icon(272)
    image.paste(icon, (96, 184), icon)

    draw.text((432, 206), "PrintPilot", font=font(FONT_SEMIBOLD, 76), fill=PAPER[:3])
    draw_wordmark(draw, (436, 304), 18, color=MUTED, tracking=0.42)
    draw.text(
        (436, 350),
        "Локальное управление",
        font=font(FONT_REGULAR, 28),
        fill=PAPER[:3],
    )
    draw.text(
        (436, 388),
        "мастерской 3D-печати",
        font=font(FONT_REGULAR, 28),
        fill=PAPER[:3],
    )
    draw.rectangle((436, 446, 476, 449), fill=ACCENT[:3])

    meta_font = font(FONT_MONO, 15)
    draw.text((436, 486), "RUST · TAURI 2 · SVELTE 5", font=meta_font, fill=MUTED[:3])
    draw.text((436, 514), f"WINDOWS · LINUX · v{version}", font=meta_font, fill=MUTED[:3])

    badge_font = font(FONT_MONO, 12)
    badge_text = "LOCAL-FIRST"
    badge_tracking = 0.24
    badge_width = tracked_width(draw, badge_text, badge_font, badge_tracking) + 32
    draw.rounded_rectangle(
        (432, 132, 432 + badge_width, 168), radius=6, outline=ACCENT[:3], width=2
    )
    draw_tracked(draw, (448, 143), badge_text, badge_font, ACCENT, badge_tracking)

    return image


def main() -> None:
    ICONS_DIR.mkdir(parents=True, exist_ok=True)
    DOCS_DIR.mkdir(parents=True, exist_ok=True)

    version = read_version()

    icon = build_icon(1024)
    icon.save(ICONS_DIR / "source.png")
    icon.save(DOCS_DIR / "icon.png")

    header = build_nsis_header()
    header.save(ROOT / "src-tauri" / "nsis-header.bmp", format="BMP")

    sidebar = build_nsis_sidebar(version)
    sidebar.save(ROOT / "src-tauri" / "nsis-sidebar.bmp", format="BMP")

    social = build_social_preview(version)
    social.save(DOCS_DIR / "social-preview.png", optimize=True)

    print(f"version: {version}")
    for path in (
        ICONS_DIR / "source.png",
        DOCS_DIR / "icon.png",
        ROOT / "src-tauri" / "nsis-header.bmp",
        ROOT / "src-tauri" / "nsis-sidebar.bmp",
        DOCS_DIR / "social-preview.png",
    ):
        print(f"written: {path.relative_to(ROOT)} ({path.stat().st_size} bytes)")


def read_version() -> str:
    """Версия из [workspace.package] — единственный источник для ассетов."""
    in_section = False
    for line in (ROOT / "Cargo.toml").read_text(encoding="utf-8").splitlines():
        stripped = line.strip()
        if stripped.startswith("["):
            in_section = stripped == "[workspace.package]"
            continue
        if in_section and stripped.startswith("version"):
            return stripped.split("=", 1)[1].strip().strip('"')
    return "0.1.0"


if __name__ == "__main__":
    main()
