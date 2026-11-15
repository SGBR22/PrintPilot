"""Fast G-code and 3MF preflight parser for 3D printing workshop cockpit.

Extracts slicing metadata, multi-material filament usage, print duration,
thermal settings, layer statistics, and thumbnails from OrcaSlicer,
Bambu Studio, PrusaSlicer, SuperSlicer, and Cura files.
"""

from __future__ import annotations

import base64
import io
import json
import math
import os
import re
import xml.etree.ElementTree as ET
from pathlib import Path
from typing import BinaryIO, List, Optional, Tuple, Union

from pydantic import BaseModel, Field

from print_pilot.core.models import Spool


class FilamentUsage(BaseModel):
    """Metadata for a single filament slot in multi-material or single-material prints."""

    slot_index: int = 0
    material_type: str = "PLA"
    color_hex: str = "#FFFFFF"
    vendor: Optional[str] = None
    used_grams: float = 0.0
    used_meters: float = 0.0
    matched_spool_id: Optional[int] = None


class SlicerPreflightResult(BaseModel):
    """Comprehensive preflight inspection result extracted from G-code or 3MF archive."""

    slicer: str = "Unknown"
    slicer_version: str = "Unknown"
    print_time_seconds: int = 0
    total_filament_grams: float = 0.0
    total_filament_meters: float = 0.0
    layer_height: float = 0.0
    first_layer_height: float = 0.0
    total_layers: int = 0
    bed_temperature: float = 0.0
    nozzle_temperatures: List[float] = Field(default_factory=list)
    printer_model: Optional[str] = None
    printer_profile: Optional[str] = None
    nozzle_diameter: Optional[float] = None
    filaments: List[FilamentUsage] = Field(default_factory=list)
    thumbnail_base64: Optional[str] = None
    consumption_unknown: bool = False
    warnings: List[str] = Field(default_factory=list)


def parse_time_to_seconds(time_val: Union[str, int, float]) -> int:
    """Parse time string (HMS, colon-separated, or seconds) into integer seconds."""
    if isinstance(time_val, (int, float)):
        return max(0, int(round(time_val)))

    text = str(time_val).strip()
    if not text:
        return 0

    # 1. Pure numeric seconds (e.g. "7200" or "7200s")
    clean_numeric = text.rstrip("sS").strip()
    try:
        return max(0, int(round(float(clean_numeric))))
    except ValueError:
        pass

    # 2. Colon-separated format: HH:MM:SS or MM:SS
    if ":" in text:
        parts = text.split(":")
        try:
            if len(parts) == 3:
                h, m, s = [float(p) for p in parts]
                return max(0, int(round(h * 3600 + m * 60 + s)))
            elif len(parts) == 2:
                m, s = [float(p) for p in parts]
                return max(0, int(round(m * 60 + s)))
        except ValueError:
            pass

    # 3. Unit-based string (e.g. "1d 2h 15m 30s" or "2h 15m" or "45m")
    total_seconds = 0.0
    days = re.search(r"(\d+(?:\.\d+)?)\s*d", text, re.IGNORECASE)
    hours = re.search(r"(\d+(?:\.\d+)?)\s*h", text, re.IGNORECASE)
    minutes = re.search(r"(\d+(?:\.\d+)?)\s*m(?!s)", text, re.IGNORECASE)
    seconds = re.search(r"(\d+(?:\.\d+)?)\s*s", text, re.IGNORECASE)

    if days:
        total_seconds += float(days.group(1)) * 86400
    if hours:
        total_seconds += float(hours.group(1)) * 3600
    if minutes:
        total_seconds += float(minutes.group(1)) * 60
    if seconds:
        total_seconds += float(seconds.group(1))

    return max(0, int(round(total_seconds)))


def hex_to_rgb(hex_str: str) -> Tuple[int, int, int]:
    """Convert hex string (#RGB, #RRGGBB, #RRGGBBAA) to RGB tuple."""
    clean = hex_str.strip().lstrip("#").lstrip("0x")
    if len(clean) == 3:
        clean = "".join(c * 2 for c in clean)
    elif len(clean) >= 6:
        clean = clean[:6]
    else:
        return (128, 128, 128)

    try:
        r = int(clean[0:2], 16)
        g = int(clean[2:4], 16)
        b = int(clean[4:6], 16)
        return (r, g, b)
    except ValueError:
        return (128, 128, 128)


def color_distance(hex1: str, hex2: str) -> float:
    """Calculate Euclidean distance between two hex colors in RGB space."""
    r1, g1, b1 = hex_to_rgb(hex1)
    r2, g2, b2 = hex_to_rgb(hex2)
    return math.sqrt((r1 - r2) ** 2 + (g1 - g2) ** 2 + (b1 - b2) ** 2)


def match_spools_to_slots(slots: List[FilamentUsage], spools: List[Spool]) -> List[FilamentUsage]:
    """Reserve compatible stock across slots; never substitute another material."""
    def compatible_name(value):
        return re.sub(r"^(HYPER|POLYLITE|POLYTERRA|MATTE|BASIC)\s+", "", value.strip().upper())
    available = {s.id: s.weight_remaining for s in spools if not s.is_archived}
    for slot in slots:
        material = compatible_name(slot.material_type)
        candidates = [s for s in spools if not s.is_archived and
                      compatible_name(s.material) == material and
                      available.get(s.id, 0) >= slot.used_grams and s.weight_remaining > 0]
        if not candidates:
            slot.matched_spool_id = None
            continue
        best = min(candidates, key=lambda s: color_distance(s.color_hex, slot.color_hex))
        slot.matched_spool_id = best.id
        available[best.id] -= slot.used_grams
    return slots


class FastGCodeParser:
    """High-speed G-code metadata parser using head/tail seeker pattern."""

    CHUNK_SIZE: int = 65536  # 64 KB
    MAX_THUMBNAIL_BYTES: int = 16 * 1024 * 1024

    @classmethod
    def _thumbnail_prefix_limit(cls, head: bytes, file_size: int) -> int:
        header = re.search(
            rb";\s*thumbnail(?:_JPG)?\s+begin\s+\d+x\d+\s+(\d+)",
            head,
            re.IGNORECASE,
        )
        if not header:
            return 0
        decoded_size = int(header.group(1))
        if decoded_size <= 0 or decoded_size > cls.MAX_THUMBNAIL_BYTES:
            return 0
        encoded_size = 4 * ((decoded_size + 2) // 3)
        # Allow normal comment-line wrapping while keeping reads strictly bounded.
        return min(file_size, min(cls.MAX_THUMBNAIL_BYTES * 2, header.end() + encoded_size * 2 + 256))

    @classmethod
    def _read_head_and_tail(cls, source: Union[bytes, str, BinaryIO, Path]) -> Tuple[str, str, Optional[bytes]]:
        """Read the first and last 64 KB of data without reading multi-gigabyte files into memory."""
        full_bytes: Optional[bytes] = None

        if isinstance(source, (str, Path)) and os.path.isfile(str(source)):
            path = Path(source)
            size = path.stat().st_size
            with open(path, "rb") as f:
                if size <= cls.CHUNK_SIZE * 2:
                    full_bytes = f.read()
                    text = full_bytes.decode("utf-8", errors="ignore")
                    return text, "", full_bytes
                head_b = f.read(cls.CHUNK_SIZE)
                f.seek(max(cls.CHUNK_SIZE, size - cls.CHUNK_SIZE))
                tail_b = f.read(cls.CHUNK_SIZE)
                prefix_limit = cls._thumbnail_prefix_limit(head_b, size)
                if prefix_limit:
                    f.seek(0)
                    full_bytes = f.read(prefix_limit)
                return (
                    head_b.decode("utf-8", errors="ignore"),
                    tail_b.decode("utf-8", errors="ignore"),
                    full_bytes,
                )

        if isinstance(source, (bytes, bytearray)):
            full_bytes = bytes(source)
            if len(full_bytes) <= cls.CHUNK_SIZE * 2:
                text = full_bytes.decode("utf-8", errors="ignore")
                return text, "", full_bytes
            head_b = full_bytes[: cls.CHUNK_SIZE]
            tail_b = full_bytes[-cls.CHUNK_SIZE :]
            return (
                head_b.decode("utf-8", errors="ignore"),
                tail_b.decode("utf-8", errors="ignore"),
                full_bytes,
            )

        if hasattr(source, "read") and hasattr(source, "seek"):
            # File-like object
            source.seek(0, os.SEEK_END)
            size = source.tell()
            source.seek(0)
            if size <= cls.CHUNK_SIZE * 2:
                full_bytes = source.read()
                text = full_bytes.decode("utf-8", errors="ignore")
                return text, "", full_bytes
            head_b = source.read(cls.CHUNK_SIZE)
            source.seek(max(cls.CHUNK_SIZE, size - cls.CHUNK_SIZE))
            tail_b = source.read(cls.CHUNK_SIZE)
            prefix_limit = cls._thumbnail_prefix_limit(head_b, size)
            if prefix_limit:
                source.seek(0)
                full_bytes = source.read(prefix_limit)
            return (
                head_b.decode("utf-8", errors="ignore"),
                tail_b.decode("utf-8", errors="ignore"),
                full_bytes,
            )

        if isinstance(source, str):
            # Raw G-code string
            raw_b = source.encode("utf-8")
            if len(raw_b) <= cls.CHUNK_SIZE * 2:
                return source, "", raw_b
            head_b = raw_b[: cls.CHUNK_SIZE]
            tail_b = raw_b[-cls.CHUNK_SIZE :]
            return (
                head_b.decode("utf-8", errors="ignore"),
                tail_b.decode("utf-8", errors="ignore"),
                raw_b,
            )

        return "", "", None

    @classmethod
    def _extract_thumbnail(cls, text: str, full_bytes: Optional[bytes] = None) -> Optional[str]:
        """Extract embedded base64 thumbnail from G-code comments."""
        # Look for thumbnail block
        pattern = re.compile(
            r";\s*thumbnail(?:_JPG)?\s+begin\s+(\d+)x(\d+)\s+(\d+)\s*\n(.*?)\n;\s*thumbnail(?:_JPG)?\s+end",
            re.DOTALL | re.IGNORECASE,
        )
        matches = list(pattern.finditer(text))
        if full_bytes:
            bounded_prefix = full_bytes[: cls.MAX_THUMBNAIL_BYTES * 2]
            if re.search(
                rb";\s*thumbnail(?:_JPG)?\s+begin",
                bounded_prefix,
                re.IGNORECASE,
            ):
                prefix_text = bounded_prefix.decode("utf-8", errors="ignore")
                matches.extend(pattern.finditer(prefix_text))
        matches = [
            match
            for match in matches
            if 0 < int(match.group(3)) <= cls.MAX_THUMBNAIL_BYTES
        ]
        if not matches:
            return None

        # Pick the largest thumbnail if multiple resolutions exist
        best_match = max(
            matches,
            key=lambda m: int(m.group(1)) * int(m.group(2)),
        )

        raw_block = best_match.group(4)
        # Clean lines: remove leading semicolons and whitespace
        cleaned_b64 = "".join(
            line.lstrip(";").strip()
            for line in raw_block.splitlines()
            if line.strip()
        )

        if not cleaned_b64:
            return None
        if len(cleaned_b64) > 4 * ((cls.MAX_THUMBNAIL_BYTES + 2) // 3):
            return None

        mime = "image/jpeg" if "thumbnail_JPG" in best_match.group(0) or cleaned_b64.startswith("/9j/") else "image/png"
        return f"data:{mime};base64,{cleaned_b64}"

    @classmethod
    def parse(cls, source: Union[bytes, str, BinaryIO, Path]) -> SlicerPreflightResult:
        """Parse G-code file or stream and return preflight metadata."""
        head, tail, full_bytes = cls._read_head_and_tail(source)
        combined = f"{head}\n{tail}"

        result = SlicerPreflightResult()

        # 1. Detect Slicer and Version
        if re.search(r"OrcaSlicer", combined, re.IGNORECASE):
            result.slicer = "OrcaSlicer"
            v_match = re.search(r";\s*generated by OrcaSlicer\s+([\w\.\-]+)", combined, re.IGNORECASE)
            if v_match:
                result.slicer_version = v_match.group(1)
        elif re.search(r"BambuStudio|Bambu\s+Studio", combined, re.IGNORECASE):
            result.slicer = "Bambu Studio"
            v_match = re.search(r";\s*generated by Bambu\s*Studio\s+([\w\.\-]+)", combined, re.IGNORECASE)
            if v_match:
                result.slicer_version = v_match.group(1)
        elif re.search(r"PrusaSlicer", combined, re.IGNORECASE):
            result.slicer = "PrusaSlicer"
            v_match = re.search(r";\s*generated by PrusaSlicer\s+([\w\.\-\+]+)", combined, re.IGNORECASE)
            if v_match:
                result.slicer_version = v_match.group(1)
        elif re.search(r"SuperSlicer", combined, re.IGNORECASE):
            result.slicer = "SuperSlicer"
            v_match = re.search(r";\s*generated by SuperSlicer\s+([\w\.\-\+]+)", combined, re.IGNORECASE)
            if v_match:
                result.slicer_version = v_match.group(1)
        elif re.search(r"Cura|Cura_SteamEngine", combined, re.IGNORECASE):
            result.slicer = "Cura"
            v_match = re.search(r";\s*Generated with (?:Cura_SteamEngine|Ultimaker Cura)\s+([\w\.\-]+)", combined, re.IGNORECASE)
            if v_match:
                result.slicer_version = v_match.group(1)

        # 2. Print Time
        time_match = (
            re.search(r";\s*estimated printing time \([^)]+\)\s*=\s*(.+)", combined, re.IGNORECASE)
            or re.search(r";\s*estimated printing time\s*=\s*(.+)", combined, re.IGNORECASE)
            or re.search(r";\s*model printing time\s*=\s*(.+)", combined, re.IGNORECASE)
            or re.search(r";\s*TIME:(\d+)", combined, re.IGNORECASE)
            or re.search(r";\s*TIME_ELAPSED:(\d+)", combined, re.IGNORECASE)
        )
        if time_match:
            result.print_time_seconds = parse_time_to_seconds(time_match.group(1))

        # 3. Layer Statistics
        layer_h_match = re.search(r";\s*(?:layer_height|Layer height)\s*[:=]\s*([\d\.]+)", combined, re.IGNORECASE)
        if layer_h_match:
            try:
                result.layer_height = float(layer_h_match.group(1))
            except ValueError:
                pass

        first_layer_h_match = re.search(r";\s*first_layer_height\s*=\s*([\d\.]+)", combined, re.IGNORECASE)
        if first_layer_h_match:
            try:
                result.first_layer_height = float(first_layer_h_match.group(1))
            except ValueError:
                pass
        elif result.layer_height > 0:
            result.first_layer_height = result.layer_height

        total_layers_match = (
            re.search(r";\s*(?:total layers count|total_layer_number)\s*[:=]\s*(\d+)", combined, re.IGNORECASE)
            or re.search(r";\s*LAYER_COUNT:(\d+)", combined, re.IGNORECASE)
        )
        if total_layers_match:
            try:
                result.total_layers = int(total_layers_match.group(1))
            except ValueError:
                pass

        # 4. Temperatures
        bed_temp_match = (
            re.search(r";\s*(?:bed_temperature|first_layer_bed_temperature)\s*=\s*([\d\.]+)", combined, re.IGNORECASE)
            or re.search(r"(?:M190|M140)\s+S(\d+)", combined)
        )
        if bed_temp_match:
            try:
                result.bed_temperature = float(bed_temp_match.group(1))
            except ValueError:
                pass

        nozzle_match = (
            re.search(r";\s*(?:nozzle_temperature|temperature|first_layer_temperature)\s*=\s*([0-9\.,\s]+)", combined, re.IGNORECASE)
        )
        if nozzle_match:
            raw_temps = re.split(r"[,;]", nozzle_match.group(1))
            temps: List[float] = []
            for t in raw_temps:
                t_str = t.strip()
                if t_str:
                    try:
                        temps.append(float(t_str))
                    except ValueError:
                        pass
            if temps:
                result.nozzle_temperatures = temps
        else:
            m104_matches = re.findall(r"(?:M104|M109)\s+S(\d+)", combined)
            if m104_matches:
                result.nozzle_temperatures = [float(m104_matches[0])]

        # 5. Filament Consumption & Multi-material Slots
        filament_types_raw = re.search(r";\s*filament_type\s*=\s*(.+)", combined, re.IGNORECASE)
        filament_colours_raw = re.search(r";\s*filament_colour\s*=\s*(.+)", combined, re.IGNORECASE)
        filament_vendors_raw = re.search(r";\s*filament_vendor\s*=\s*(.+)", combined, re.IGNORECASE)
        filament_grams_raw = re.search(r";\s*(?:total\s+)?filament used \[g\]\s*=\s*(.+)", combined, re.IGNORECASE)
        filament_mm_raw = re.search(r";\s*(?:total\s+)?filament used \[mm\]\s*=\s*(.+)", combined, re.IGNORECASE)
        filament_m_raw = re.search(r";\s*(?:total\s+)?filament used \[m\]\s*=\s*(.+)", combined, re.IGNORECASE)

        types_list = [t.strip() for t in re.split(r"[;,]", filament_types_raw.group(1))] if filament_types_raw else []
        colors_list = [c.strip() for c in re.split(r"[;,]", filament_colours_raw.group(1))] if filament_colours_raw else []
        vendors_list = [v.strip() for v in re.split(r"[;,]", filament_vendors_raw.group(1))] if filament_vendors_raw else []

        grams_list: List[float] = []
        if filament_grams_raw:
            for val in re.split(r"[;,]", filament_grams_raw.group(1)):
                try:
                    grams_list.append(float(val.strip()))
                except ValueError:
                    pass

        meters_list: List[float] = []
        if filament_m_raw:
            for val in re.split(r"[;,]", filament_m_raw.group(1)):
                try:
                    meters_list.append(float(val.strip()))
                except ValueError:
                    pass
        elif filament_mm_raw:
            for val in re.split(r"[;,]", filament_mm_raw.group(1)):
                try:
                    meters_list.append(round(float(val.strip()) / 1000.0, 3))
                except ValueError:
                    pass

        # Cura filament pattern: ;Filament used: 12.34m or ;Filament used: [12.34m, 5.67m] or ;Filament used: 45.2g
        cura_fil_match = re.search(r";\s*Filament used\s*:\s*(.+)", combined, re.IGNORECASE)
        if cura_fil_match and not grams_list and not meters_list:
            raw_cura = cura_fil_match.group(1).strip("[]")
            for chunk in raw_cura.split(","):
                chunk = chunk.strip()
                if chunk.endswith("mm"):
                    try:
                        meters_list.append(round(float(chunk[:-2].strip()) / 1000.0, 3))
                    except ValueError:
                        pass
                elif chunk.endswith("m"):
                    try:
                        meters_list.append(float(chunk[:-1].strip()))
                    except ValueError:
                        pass
                elif chunk.endswith("g"):
                    try:
                        grams_list.append(float(chunk[:-1].strip()))
                    except ValueError:
                        pass

        # Approximate grams from meters if grams absent (assuming PLA 1.75mm -> ~2.98 g/m)
        if meters_list and not grams_list:
            grams_list = [round(m * 2.98, 2) for m in meters_list]
        elif grams_list and not meters_list:
            meters_list = [round(g / 2.98, 3) for g in grams_list]

        # Determine number of slots
        num_slots = max(
            len(types_list),
            len(colors_list),
            len(grams_list),
            len(meters_list),
            1 if (grams_list or meters_list) else 0,
        )

        filaments: List[FilamentUsage] = []
        for idx in range(num_slots):
            mat = types_list[idx] if idx < len(types_list) and types_list[idx] else "PLA"
            col = colors_list[idx] if idx < len(colors_list) and colors_list[idx] else "#3b82f6"
            if not col.startswith("#"):
                col = f"#{col}"
            # Normalize 8-digit hex (e.g. #FF8000FF in Orca) to standard 6-digit hex
            if len(col) == 9:
                col = col[:7]

            ven = vendors_list[idx] if idx < len(vendors_list) and vendors_list[idx] else None
            g_used = grams_list[idx] if idx < len(grams_list) else 0.0
            m_used = meters_list[idx] if idx < len(meters_list) else 0.0

            filaments.append(
                FilamentUsage(
                    slot_index=idx,
                    material_type=mat,
                    color_hex=col,
                    vendor=ven,
                    used_grams=round(g_used, 2),
                    used_meters=round(m_used, 3),
                )
            )

        result.filaments = filaments
        result.total_filament_grams = round(sum(f.used_grams for f in filaments), 2)
        result.total_filament_meters = round(sum(f.used_meters for f in filaments), 3)

        # 6. Embedded Thumbnail
        result.thumbnail_base64 = cls._extract_thumbnail(combined, full_bytes=full_bytes)

        if result.total_filament_grams == 0.0 and result.total_filament_meters == 0.0:
            result.consumption_unknown = True
            result.warnings.append("Расход филамента не указан или не определен в метаданных файла")

        return result


class Fast3MFParser:
    """Parser for 3MF project archives (Bambu Studio, OrcaSlicer, PrusaSlicer)."""

    MAX_ARCHIVE_BYTES = 100 * 1024 * 1024
    MAX_FILES = 1000
    MAX_MEMBER_UNCOMPRESSED_BYTES = 64 * 1024 * 1024
    MAX_TOTAL_UNCOMPRESSED_BYTES = 256 * 1024 * 1024
    MAX_COMPRESSION_RATIO = 200
    MAX_XML_BYTES = 5 * 1024 * 1024

    @classmethod
    def _parse_project_settings(
        cls, settings: dict, result: SlicerPreflightResult
    ) -> None:
        def first_value(key: str) -> Optional[str]:
            value = settings.get(key)
            if isinstance(value, list):
                value = value[0] if value else None
            if value is None:
                return None
            return str(value).strip() or None

        result.printer_model = (
            first_value("printer_model")
            or first_value("printer_model_id")
        )
        result.printer_profile = (
            first_value("printer_settings_id")
            or first_value("printer_model")
            or result.printer_model
        )
        raw_nozzle = first_value("nozzle_diameter")
        if raw_nozzle:
            try:
                nozzle_diameter = float(raw_nozzle)
            except ValueError:
                return
            if math.isfinite(nozzle_diameter) and nozzle_diameter > 0:
                result.nozzle_diameter = nozzle_diameter

    @classmethod
    def _parse_xml_element(cls, root: ET.Element, result: SlicerPreflightResult) -> None:
        """Parse XML metadata from slice_info.config, model_settings.config, or similar."""
        # 1. Detect Slicer
        header_slicer = root.find(".//header/slicer")
        if header_slicer is not None:
            raw_slicer = header_slicer.text.strip() if header_slicer.text else ""
            if "bambu" in raw_slicer.lower():
                result.slicer = "Bambu Studio"
            elif "orca" in raw_slicer.lower():
                result.slicer = "OrcaSlicer"
            elif "prusa" in raw_slicer.lower():
                result.slicer = "PrusaSlicer"
            elif raw_slicer:
                result.slicer = raw_slicer
            result.slicer_version = header_slicer.attrib.get("version", result.slicer_version)
        elif result.slicer == "Unknown":
            slicer_tag = root.find(".//slicer")
            if slicer_tag is not None and slicer_tag.text:
                result.slicer = slicer_tag.text.strip()
                result.slicer_version = slicer_tag.attrib.get("version", result.slicer_version)

        # 2. Extract plate or root metrics
        plate_candidates = root.findall(".//plate")
        targets = plate_candidates if plate_candidates else [root]

        for plate in targets:
            # A. Direct XML attributes on plate
            for attr_name, attr_val in plate.attrib.items():
                attr_key = attr_name.lower()
                if attr_key in ("prediction", "print_time") and result.print_time_seconds == 0:
                    result.print_time_seconds = parse_time_to_seconds(attr_val)
                elif attr_key in ("weight", "total_weight", "total_filament_grams") and result.total_filament_grams == 0:
                    try:
                        result.total_filament_grams = float(attr_val)
                    except ValueError:
                        pass
                elif attr_key in ("total_filament_meters", "length", "used_m") and result.total_filament_meters == 0:
                    try:
                        result.total_filament_meters = float(attr_val)
                    except ValueError:
                        pass
                elif attr_key in ("layer_height",) and result.layer_height == 0:
                    try:
                        result.layer_height = float(attr_val)
                    except ValueError:
                        pass
                elif attr_key in ("first_layer_height",) and result.first_layer_height == 0:
                    try:
                        result.first_layer_height = float(attr_val)
                    except ValueError:
                        pass
                elif attr_key in ("total_layer_number", "total_layers", "layer_count") and result.total_layers == 0:
                    try:
                        result.total_layers = int(attr_val)
                    except ValueError:
                        pass
                elif attr_key in ("bed_temperature", "bed_temp") and result.bed_temperature == 0:
                    try:
                        result.bed_temperature = float(attr_val)
                    except ValueError:
                        pass
                elif attr_key in ("nozzle_temperature", "nozzle_temp", "temperature") and not result.nozzle_temperatures:
                    try:
                        result.nozzle_temperatures = [float(attr_val)]
                    except ValueError:
                        pass

            # B. Direct child tags inside plate (e.g. <prediction>7200</prediction>)
            for child in plate:
                tag = child.tag.split("}")[-1].lower()
                text = (child.text or "").strip()
                if not text:
                    continue
                if tag in ("prediction", "print_time") and result.print_time_seconds == 0:
                    result.print_time_seconds = parse_time_to_seconds(text)
                elif tag in ("weight", "total_weight", "total_filament_grams") and result.total_filament_grams == 0:
                    try:
                        result.total_filament_grams = float(text)
                    except ValueError:
                        pass
                elif tag in ("total_filament_meters", "total_length") and result.total_filament_meters == 0:
                    try:
                        result.total_filament_meters = float(text)
                    except ValueError:
                        pass
                elif tag in ("layer_height",) and result.layer_height == 0:
                    try:
                        result.layer_height = float(text)
                    except ValueError:
                        pass
                elif tag in ("first_layer_height",) and result.first_layer_height == 0:
                    try:
                        result.first_layer_height = float(text)
                    except ValueError:
                        pass
                elif tag in ("total_layer_number", "total_layers", "layer_count") and result.total_layers == 0:
                    try:
                        result.total_layers = int(text)
                    except ValueError:
                        pass
                elif tag in ("bed_temperature",) and result.bed_temperature == 0:
                    try:
                        result.bed_temperature = float(text)
                    except ValueError:
                        pass
                elif tag in ("nozzle_temperature",) and not result.nozzle_temperatures:
                    try:
                        result.nozzle_temperatures = [float(text)]
                    except ValueError:
                        pass

            # C. <metadata key="..." value="..."/>
            for meta in plate.findall(".//metadata"):
                k = meta.attrib.get("key", "").lower()
                v = meta.attrib.get("value", "")
                if k in ("prediction", "print_time") and result.print_time_seconds == 0:
                    result.print_time_seconds = parse_time_to_seconds(v)
                elif k in ("weight", "total_weight", "total_filament_grams") and result.total_filament_grams == 0:
                    try:
                        result.total_filament_grams = float(v)
                    except ValueError:
                        pass
                elif k in ("total_filament_meters",) and result.total_filament_meters == 0:
                    try:
                        result.total_filament_meters = float(v)
                    except ValueError:
                        pass
                elif k in ("layer_height",) and result.layer_height == 0:
                    try:
                        result.layer_height = float(v)
                    except ValueError:
                        pass
                elif k in ("first_layer_height",) and result.first_layer_height == 0:
                    try:
                        result.first_layer_height = float(v)
                    except ValueError:
                        pass
                elif k in ("total_layer_number", "total_layers", "layer_count") and result.total_layers == 0:
                    try:
                        result.total_layers = int(v)
                    except ValueError:
                        pass
                elif k in ("bed_temperature",) and result.bed_temperature == 0:
                    try:
                        result.bed_temperature = float(v)
                    except ValueError:
                        pass
                elif k in ("nozzle_temperature",) and not result.nozzle_temperatures:
                    try:
                        result.nozzle_temperatures = [float(v)]
                    except ValueError:
                        pass

            # D. Extract <filament> nodes
            filament_nodes = plate.findall(".//filament")
            if not filament_nodes and plate is not root:
                filament_nodes = root.findall(".//filament")

            if filament_nodes and not result.filaments:
                filaments: List[FilamentUsage] = []
                for idx, fil in enumerate(filament_nodes):
                    # Slot index: slice_info.config filament ids are 1-based slot
                    # numbers (Bambu Studio / OrcaSlicer); fall back to 0-based
                    # slot_id/index attributes, then to document order.
                    slot_idx = idx
                    raw_id = fil.attrib.get("id")
                    if raw_id:
                        try:
                            f_idx = int(raw_id)
                            if f_idx >= 1:
                                slot_idx = f_idx - 1
                        except ValueError:
                            pass
                    else:
                        for alt_key in ("slot_id", "index"):
                            raw_alt = fil.attrib.get(alt_key)
                            if raw_alt:
                                try:
                                    slot_idx = int(raw_alt)
                                except ValueError:
                                    pass
                                break

                    # Material type
                    f_type = (
                        fil.attrib.get("type")
                        or fil.attrib.get("material")
                        or fil.attrib.get("material_type")
                        or "PLA"
                    )

                    # Color
                    f_color = (
                        fil.attrib.get("color")
                        or fil.attrib.get("colour")
                        or fil.attrib.get("color_hex")
                        or "#3b82f6"
                    )
                    if not f_color.startswith("#"):
                        f_color = f"#{f_color}"
                    if len(f_color) == 9:
                        f_color = f_color[:7]

                    # Vendor
                    f_vendor = (
                        fil.attrib.get("vendor")
                        or fil.attrib.get("brand")
                        or fil.attrib.get("tray_sub_brands")
                    )

                    # Used grams & meters
                    f_used_g = 0.0
                    f_used_m = 0.0

                    raw_g = (
                        fil.attrib.get("used_g")
                        or fil.attrib.get("weight")
                        or fil.attrib.get("used_grams")
                        or fil.attrib.get("total_weight")
                    )
                    if raw_g:
                        try:
                            f_used_g = float(raw_g)
                        except ValueError:
                            pass

                    raw_m = (
                        fil.attrib.get("used_m")
                        or fil.attrib.get("length")
                        or fil.attrib.get("used_meters")
                    )
                    if raw_m:
                        try:
                            f_used_m = float(raw_m)
                        except ValueError:
                            pass
                    elif fil.attrib.get("used_mm"):
                        try:
                            f_used_m = round(float(fil.attrib.get("used_mm")) / 1000.0, 3)
                        except ValueError:
                            pass

                    # Nested metadata tags inside filament
                    for child_meta in fil.findall(".//metadata"):
                        c_k = child_meta.attrib.get("key", "").lower()
                        c_v = child_meta.attrib.get("value", "")
                        if c_k in ("type", "material") and not fil.attrib.get("type"):
                            f_type = c_v
                        elif c_k in ("color", "colour") and not fil.attrib.get("color"):
                            f_color = f"#{c_v.lstrip('#')}"[:7]
                        elif c_k in ("used_g", "weight") and f_used_g == 0:
                            try:
                                f_used_g = float(c_v)
                            except ValueError:
                                pass
                        elif c_k in ("used_m", "length") and f_used_m == 0:
                            try:
                                f_used_m = float(c_v)
                            except ValueError:
                                pass

                    if f_used_g == 0.0 and f_used_m > 0.0:
                        f_used_g = round(f_used_m * 2.98, 2)
                    elif f_used_m == 0.0 and f_used_g > 0.0:
                        f_used_m = round(f_used_g / 2.98, 3)

                    filaments.append(
                        FilamentUsage(
                            slot_index=slot_idx,
                            material_type=f_type,
                            color_hex=f_color,
                            vendor=f_vendor,
                            used_grams=round(f_used_g, 2),
                            used_meters=round(f_used_m, 3),
                        )
                    )

                if filaments:
                    result.filaments = filaments
                    if result.total_filament_grams == 0:
                        result.total_filament_grams = round(sum(f.used_grams for f in filaments), 2)
                    if result.total_filament_meters == 0:
                        result.total_filament_meters = round(sum(f.used_meters for f in filaments), 3)

        if result.slicer == "Unknown":
            result.slicer = "OrcaSlicer"

    @classmethod
    def parse(cls, source: Union[bytes, BinaryIO, Path, str]) -> SlicerPreflightResult:
        """Inspect a bounded 3MF zip container and always close its archive handle."""
        import zipfile

        if isinstance(source, (str, Path)) and os.path.isfile(str(source)):
            archive_path = Path(source)
            if archive_path.stat().st_size > cls.MAX_ARCHIVE_BYTES:
                raise ValueError("3MF archive exceeds the compressed size limit")
            with zipfile.ZipFile(archive_path, "r") as zip_file:
                return cls._parse_archive(zip_file)
        elif isinstance(source, (bytes, bytearray)):
            if len(source) > cls.MAX_ARCHIVE_BYTES:
                raise ValueError("3MF archive exceeds the compressed size limit")
            with zipfile.ZipFile(io.BytesIO(bytes(source)), "r") as zip_file:
                return cls._parse_archive(zip_file)
        elif hasattr(source, "read"):
            data = source.read(cls.MAX_ARCHIVE_BYTES + 1)
            if len(data) > cls.MAX_ARCHIVE_BYTES:
                raise ValueError("3MF archive exceeds the compressed size limit")
            with zipfile.ZipFile(io.BytesIO(data), "r") as zip_file:
                return cls._parse_archive(zip_file)
        else:
            raise ValueError("Unsupported source type for 3MF archive")

    @classmethod
    def _parse_archive(cls, zip_file) -> SlicerPreflightResult:
        infos = zip_file.infolist()
        if len(infos) > cls.MAX_FILES:
            raise ValueError("3MF archive contains too many files")
        total_uncompressed = 0
        for info in infos:
            if info.is_dir():
                continue
            if info.file_size > cls.MAX_MEMBER_UNCOMPRESSED_BYTES:
                raise ValueError(f"3MF member {info.filename!r} exceeds the uncompressed size limit")
            total_uncompressed += info.file_size
            if total_uncompressed > cls.MAX_TOTAL_UNCOMPRESSED_BYTES:
                raise ValueError("3MF archive exceeds the total uncompressed size limit")
            if info.file_size and not info.compress_size:
                raise ValueError(f"3MF member {info.filename!r} has an invalid compressed size")
            if info.compress_size and info.file_size / info.compress_size > cls.MAX_COMPRESSION_RATIO:
                raise ValueError(f"3MF member {info.filename!r} exceeds the compression ratio limit")

        decompressed_total = 0

        def read_member(name: str) -> bytes:
            nonlocal decompressed_total
            info = zip_file.getinfo(name)
            if info.file_size > cls.MAX_MEMBER_UNCOMPRESSED_BYTES:
                raise ValueError(f"3MF member {name!r} exceeds the uncompressed size limit")
            if decompressed_total + info.file_size > cls.MAX_TOTAL_UNCOMPRESSED_BYTES:
                raise ValueError("3MF archive exceeds the total uncompressed size limit")
            member_data = bytearray()
            with zip_file.open(info, "r") as member:
                while True:
                    chunk = member.read(
                        min(1024 * 1024, cls.MAX_MEMBER_UNCOMPRESSED_BYTES + 1 - len(member_data))
                    )
                    if not chunk:
                        break
                    member_data.extend(chunk)
                    decompressed_total += len(chunk)
                    if len(member_data) > cls.MAX_MEMBER_UNCOMPRESSED_BYTES:
                        raise ValueError(
                            f"3MF member {name!r} exceeds the uncompressed size limit"
                        )
                    if decompressed_total > cls.MAX_TOTAL_UNCOMPRESSED_BYTES:
                        raise ValueError(
                            "3MF archive exceeds the total uncompressed size limit"
                        )
            return bytes(member_data)

        result = SlicerPreflightResult()
        names = zip_file.namelist()

        project_settings_name = next(
            (
                name
                for name in names
                if name.lower().endswith("metadata/project_settings.config")
            ),
            None,
        )
        if project_settings_name:
            try:
                project_settings = json.loads(read_member(project_settings_name))
                if isinstance(project_settings, dict):
                    cls._parse_project_settings(project_settings, result)
            except (json.JSONDecodeError, UnicodeDecodeError):
                pass

        # 1. Search for Bambu / Orca XML config files (slice_info.config, model_settings.config, etc.)
        config_candidates = [
            n for n in names
            if n.lower().endswith(("metadata/slice_info.config", "metadata/model_settings.config", "metadata/slice_info.xml"))
            or ("metadata/" in n.lower() and n.lower().endswith((".config", ".xml")) and not n.lower().endswith(("prusaslicer.config", "slic3r_pe.config")))
        ]
        config_candidates = [
            name for name in config_candidates
            if not name.lower().endswith("metadata/project_settings.config")
        ]
        config_candidates.sort(
            key=lambda x: 0 if "slice_info" in x.lower() else (1 if "model_settings" in x.lower() else 2)
        )

        for cfg_name in config_candidates:
            try:
                xml_bytes = read_member(cfg_name)
                if len(xml_bytes) > cls.MAX_XML_BYTES:
                    continue
                if b"<!ENTITY" in xml_bytes or b"<!DOCTYPE" in xml_bytes:
                    raise ValueError(f"Unsafe XML content detected in {cfg_name}")
                root = ET.fromstring(xml_bytes)
                cls._parse_xml_element(root, result)
            except (ET.ParseError, UnicodeDecodeError, KeyError, ValueError):
                pass

        # 2. Check for PrusaSlicer config (Metadata/PrusaSlicer.config or Metadata/Slic3r_PE.config)
        prusa_cfg_name = next(
            (n for n in names if n.lower().endswith(("metadata/prusaslicer.config", "metadata/slic3r_pe.config"))),
            None,
        )
        if prusa_cfg_name and (result.slicer in ("Unknown", "OrcaSlicer") and result.print_time_seconds == 0):
            cfg_bytes = read_member(prusa_cfg_name)
            parsed_cfg = FastGCodeParser.parse(cfg_bytes)
            result.slicer = parsed_cfg.slicer if parsed_cfg.slicer != "Unknown" else "PrusaSlicer"
            result.slicer_version = parsed_cfg.slicer_version
            if parsed_cfg.print_time_seconds > 0:
                result.print_time_seconds = parsed_cfg.print_time_seconds
            if parsed_cfg.total_filament_grams > 0:
                result.total_filament_grams = parsed_cfg.total_filament_grams
            if parsed_cfg.total_filament_meters > 0:
                result.total_filament_meters = parsed_cfg.total_filament_meters
            if parsed_cfg.layer_height > 0:
                result.layer_height = parsed_cfg.layer_height
            if parsed_cfg.first_layer_height > 0:
                result.first_layer_height = parsed_cfg.first_layer_height
            if parsed_cfg.total_layers > 0:
                result.total_layers = parsed_cfg.total_layers
            if parsed_cfg.bed_temperature > 0:
                result.bed_temperature = parsed_cfg.bed_temperature
            if parsed_cfg.nozzle_temperatures:
                result.nozzle_temperatures = parsed_cfg.nozzle_temperatures
            if parsed_cfg.filaments:
                result.filaments = parsed_cfg.filaments

        # 3. Fallback to parsing embedded G-code file if metrics are missing
        if result.print_time_seconds == 0 or not result.filaments or result.total_filament_grams == 0:
            gcode_candidates = [n for n in names if n.lower().endswith(".gcode")]
            gcode_candidates.sort(
                key=lambda x: (
                    0 if "plate_1.gcode" in x.lower()
                    else (1 if "plate_" in x.lower()
                    else (2 if "metadata/" in x.lower() else 3))
                )
            )
            if gcode_candidates:
                gcode_name = gcode_candidates[0]
                gcode_bytes = read_member(gcode_name)
                fallback_res = FastGCodeParser.parse(gcode_bytes)
                if result.slicer in ("Unknown", "OrcaSlicer") and fallback_res.slicer != "Unknown":
                    result.slicer = fallback_res.slicer
                    result.slicer_version = fallback_res.slicer_version
                if result.print_time_seconds == 0:
                    result.print_time_seconds = fallback_res.print_time_seconds
                if not any(slot.used_grams > 0 for slot in result.filaments) and fallback_res.filaments:
                    result.filaments = fallback_res.filaments
                if result.total_filament_grams == 0:
                    result.total_filament_grams = fallback_res.total_filament_grams
                if result.total_filament_meters == 0:
                    result.total_filament_meters = fallback_res.total_filament_meters
                if result.layer_height == 0:
                    result.layer_height = fallback_res.layer_height
                if result.first_layer_height == 0:
                    result.first_layer_height = fallback_res.first_layer_height
                if result.total_layers == 0:
                    result.total_layers = fallback_res.total_layers
                if result.bed_temperature == 0:
                    result.bed_temperature = fallback_res.bed_temperature
                if not result.nozzle_temperatures:
                    result.nozzle_temperatures = fallback_res.nozzle_temperatures
                if not result.thumbnail_base64:
                    result.thumbnail_base64 = fallback_res.thumbnail_base64

        # 4. Extract Thumbnail from 3MF metadata images
        if not result.thumbnail_base64:
            preview_candidates = [
                "metadata/plate_1.png",
                "metadata/thumbnail.png",
                "metadata/plate_1_small.png",
                "metadata/thumbnail_middle.png",
                "plate_1.png",
                "thumbnail.png",
            ]
            img_target = None
            for cand in preview_candidates:
                match = next((n for n in names if n.lower().endswith(cand)), None)
                if match:
                    img_target = match
                    break

            if not img_target:
                img_target = next(
                    (n for n in names if n.lower().endswith((".png", ".jpg", ".jpeg"))),
                    None,
                )

            if img_target:
                img_data = read_member(img_target)
                mime = "image/jpeg" if img_target.lower().endswith((".jpg", ".jpeg")) else "image/png"
                b64 = base64.b64encode(img_data).decode("ascii")
                result.thumbnail_base64 = f"data:{mime};base64,{b64}"

        if result.total_filament_grams == 0.0 and result.total_filament_meters == 0.0:
            result.consumption_unknown = True
            result.warnings.append("Расход филамента не указан в метаданных файла")

        return result
