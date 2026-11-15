"""Decoder of the raw Bambu Lab MQTT report into a structured dashboard model.

The printer publishes a flat JSON (`print` block) plus a `get_version` reply
(`info` block). Field meanings below come from reverse engineering the
protocol and were cross-checked against a live P1S. Nothing is invented
(AGENTS.md §1.4): a field the printer did not send stays ``None`` and a
sensor the model does not have is reported as unavailable.
"""

from __future__ import annotations

import ipaddress
import struct
from datetime import datetime, timezone
from typing import Any, Dict, List, Optional

SOURCE_TAG = "ТЕЛЕМЕТРИЯ P1S"

GCODE_STATES = {
    "IDLE": "Ожидание",
    "PREPARE": "Подготовка",
    "RUNNING": "Печать",
    "PAUSE": "Пауза",
    "FINISH": "Завершено",
    "FAILED": "Ошибка / отмена",
}

# `stg_cur` stage codes (current sub-stage of the printer firmware).
STAGES = {
    -1: "Простой", 0: "Печать", 1: "Автокалибровка стола", 2: "Нагрев стола",
    3: "Проверка механики XY", 4: "Смена филамента", 5: "Пауза (M400)",
    6: "Пауза: кончился филамент", 7: "Нагрев сопла", 8: "Калибровка экструзии",
    9: "Сканирование поверхности стола", 10: "Проверка первого слоя",
    11: "Определение типа пластины", 12: "Калибровка микролидара",
    13: "Возврат в home", 14: "Очистка сопла", 15: "Проверка температуры экструдера",
    16: "Пауза пользователем", 17: "Пауза: открыта передняя крышка",
    18: "Калибровка потока", 19: "Пауза: неисправность температуры сопла",
    20: "Пауза: неисправность температуры стола", 21: "Выгрузка филамента",
    22: "Пауза: пропущен шаг", 23: "Загрузка филамента", 24: "Калибровка шума моторов",
    25: "Пауза: потеряна связь с AMS", 26: "Пауза: низкая скорость вентилятора радиатора",
    27: "Пауза: ошибка термоконтроля камеры", 28: "Охлаждение камеры",
    29: "Пауза: пользовательский G-code", 30: "Демо шума моторов",
    31: "Пауза: филамент в сопле", 32: "Пауза: ошибка резака",
    33: "Пауза: ошибка первого слоя", 34: "Пауза: засор сопла", 255: "Простой",
}

SPEED_LEVELS = {1: "Тихий", 2: "Стандартный", 3: "Спортивный", 4: "Безумный"}

NOZZLE_TYPES = {
    "stainless_steel": "Нержавеющая сталь",
    "hardened_steel": "Закалённая сталь",
    "tungsten_carbide": "Карбид вольфрама",
    "brass": "Латунь",
}

HMS_SEVERITY = {1: "Критично", 2: "Серьёзно", 3: "Обычно", 4: "Информация"}

# Models that really carry a chamber thermistor. Others (P1S/P1P/A1) still
# publish a `chamber_temper` placeholder that must not be shown as a reading.
CHAMBER_SENSOR_MODELS = ("X1", "H2", "P2S")

SECRET_KEY_PARTS = ("token", "password", "passwd", "access_code", "ssid", "secret")


# --------------------------------------------------------------------------
# primitives
# --------------------------------------------------------------------------
def _num(value: Any) -> Optional[float]:
    if value is None or isinstance(value, bool):
        return None
    try:
        return float(value)
    except (TypeError, ValueError):
        return None


def _int(value: Any) -> Optional[int]:
    number = _num(value)
    return None if number is None else int(number)


def _round(value: Any, digits: int = 1) -> Optional[float]:
    number = _num(value)
    return None if number is None else round(number, digits)


def _int_hex(value: Any) -> Optional[int]:
    if value is None:
        return None
    try:
        return int(str(value), 16)
    except ValueError:
        return None


def fan_percent(value: Any) -> Optional[int]:
    """Fan speeds arrive as a 0..15 gear (string); convert to percent."""
    gear = _int(value)
    if gear is None:
        return None
    return max(0, min(100, round(gear / 15 * 100)))


def decode_ipv4(value: Any) -> Optional[str]:
    """`net.info[].ip` is a little-endian 32-bit integer."""
    number = _int(value)
    if not number:
        return None
    try:
        return str(ipaddress.IPv4Address(struct.pack("<I", number & 0xFFFFFFFF)))
    except (struct.error, ValueError):
        return None


def parse_dbm(value: Any) -> Optional[int]:
    if value is None:
        return None
    text = str(value).lower().replace("dbm", "").strip()
    try:
        return int(float(text))
    except ValueError:
        return None


def wifi_quality(dbm: Optional[int]) -> Optional[int]:
    """-30 dBm (excellent) .. -90 dBm (unusable) mapped to 0..100 %."""
    if dbm is None:
        return None
    return max(0, min(100, round((dbm + 90) / 60 * 100)))


def is_secret_key(key: str) -> bool:
    lowered = key.lower()
    return any(part in lowered for part in SECRET_KEY_PARTS)


def flatten(obj: Any, prefix: str = "") -> Dict[str, Any]:
    """Flattens nested JSON into dotted keys, masking secret-looking keys."""
    out: Dict[str, Any] = {}
    if isinstance(obj, dict):
        for key, value in obj.items():
            path = f"{prefix}.{key}" if prefix else str(key)
            out.update(flatten(value, path))
    elif isinstance(obj, list):
        if not obj:
            out[prefix] = []
        for index, value in enumerate(obj):
            out.update(flatten(value, f"{prefix}[{index}]"))
    else:
        out[prefix] = "<скрыто>" if is_secret_key(prefix.rsplit(".", 1)[-1]) else obj
    return out


# --------------------------------------------------------------------------
# sections
# --------------------------------------------------------------------------
def _module_by_name(info: Dict[str, Any], name: str) -> Optional[Dict[str, Any]]:
    for module in info.get("module") or []:
        if module.get("name") == name:
            return module
    return None


def decode_firmware(info: Dict[str, Any], print_block: Dict[str, Any]) -> Dict[str, Any]:
    modules: List[Dict[str, Any]] = []
    for module in info.get("module") or []:
        modules.append({
            "name": module.get("name"),
            "product": module.get("product_name") or None,
            "hw_ver": module.get("hw_ver") or None,
            "sw_ver": module.get("sw_ver") or None,
            "serial": module.get("sn") or None,
        })
    upgrade = print_block.get("upgrade_state") or {}
    return {
        "available": bool(modules),
        "modules": modules,
        "update_status": upgrade.get("status"),
        "new_version_state": upgrade.get("new_version_state"),
    }


def decode_tray(raw: Dict[str, Any], slot_index: int, exists: Optional[bool]) -> Dict[str, Any]:
    tray_type = (raw.get("tray_type") or "").strip()
    empty = not tray_type and exists is not True
    remain = _int(raw.get("remain"))
    remain = remain if remain is not None and 0 <= remain <= 100 else None
    weight = _num(raw.get("tray_weight"))
    total_len = _num(raw.get("total_len"))
    tag_uid = str(raw.get("tag_uid") or "")
    color = str(raw.get("tray_color") or "")
    cols = [c for c in (raw.get("cols") or []) if isinstance(c, str)]
    uuid = str(raw.get("tray_uuid") or "")
    return {
        "slot": slot_index,
        "state": "empty" if empty else "loaded",
        "material": tray_type or None,
        "sub_brand": (raw.get("tray_sub_brands") or "").strip() or None,
        "color_hex": f"#{color[:6]}" if len(color) >= 6 and color[:6] != "000000" else None,
        "colors": [f"#{c[:6]}" for c in cols if len(c) >= 6],
        "remain_percent": remain,
        "spool_weight_g": weight if weight else None,
        "remaining_g_estimate": round(weight * remain / 100) if weight and remain is not None else None,
        "length_m": round(total_len / 1000, 1) if total_len else None,
        "diameter_mm": _round(raw.get("tray_diameter"), 2) or None,
        "nozzle_temp_min": _int(raw.get("nozzle_temp_min")) or None,
        "nozzle_temp_max": _int(raw.get("nozzle_temp_max")) or None,
        "dry_temp": _int(raw.get("tray_temp")) or None,
        "dry_hours": _int(raw.get("tray_time")) or None,
        "k_factor": _round(raw.get("k"), 4),
        "cali_idx": _int(raw.get("cali_idx")),
        "filament_id": raw.get("tray_info_idx") or None,
        "rfid": bool(tag_uid) and set(tag_uid) != {"0"},
        "uuid": uuid if uuid and set(uuid) != {"0"} else None,
    }


def decode_ams(print_block: Dict[str, Any]) -> Dict[str, Any]:
    ams = print_block.get("ams")
    if not isinstance(ams, dict):
        return {"available": False, "units": [], "tray_now": None, "active_label": None}

    exist_bits = _int_hex(ams.get("tray_exist_bits"))
    tray_now = _int(ams.get("tray_now"))
    units: List[Dict[str, Any]] = []
    for unit in ams.get("ams") or []:
        unit_id = _int(unit.get("id")) or 0
        trays = []
        for raw in unit.get("tray") or []:
            slot = _int(raw.get("id")) or 0
            exists = None if exist_bits is None else bool((exist_bits >> (unit_id * 4 + slot)) & 1)
            tray = decode_tray(raw, slot, exists)
            tray["is_active"] = tray_now == unit_id * 4 + slot
            tray["label"] = f"AMS {unit_id + 1} · слот {slot + 1}"
            trays.append(tray)
        humidity_raw = _int(unit.get("humidity_raw"))
        units.append({
            "id": unit_id,
            "serial": unit.get("ams_id") or None,
            "humidity_percent": humidity_raw if humidity_raw and humidity_raw > 0 else None,
            "humidity_level": _int(unit.get("humidity")),
            "temperature": _round(unit.get("temp")),
            "dry_minutes": _int(unit.get("dry_time")) or None,
            "trays": trays,
        })

    active_label = None
    if tray_now is not None:
        if tray_now == 254:
            active_label = "Внешняя катушка"
        elif 0 <= tray_now < 16:
            active_label = f"AMS {tray_now // 4 + 1} · слот {tray_now % 4 + 1}"
    return {"available": True, "units": units, "tray_now": tray_now, "active_label": active_label}


def decode_external_spool(print_block: Dict[str, Any]) -> Optional[Dict[str, Any]]:
    raw = print_block.get("vt_tray")
    if not isinstance(raw, dict):
        return None
    tray = decode_tray(raw, 254, None)
    tray["label"] = "Внешняя катушка"
    tray["is_active"] = _int((print_block.get("ams") or {}).get("tray_now")) == 254
    return tray


def decode_hms(print_block: Dict[str, Any]) -> List[Dict[str, Any]]:
    items = []
    for entry in print_block.get("hms") or []:
        attr, code = _int(entry.get("attr")), _int(entry.get("code"))
        if attr is None or code is None:
            continue
        items.append({
            "code": f"{attr >> 16:04X}_{attr & 0xFFFF:04X}_{code >> 16:04X}_{code & 0xFFFF:04X}",
            "severity": HMS_SEVERITY.get(code >> 16),
        })
    return items


def decode_flags(home_flag: Any) -> Dict[str, bool]:
    """Bits of `home_flag` that were verified against a live printer."""
    value = _int(home_flag)
    if value is None:
        return {}

    def bit(n: int) -> bool:
        return bool((value >> n) & 1)

    return {
        "homed_x": bit(0), "homed_y": bit(1), "homed_z": bit(2),
        "voltage_220v": bit(3), "auto_recovery": bit(4),
        "ams_auto_switch": bit(10), "sound": bit(17), "wired_network": bit(18),
    }


def decode_camera(print_block: Dict[str, Any]) -> Dict[str, Any]:
    cam = print_block.get("ipcam")
    if not isinstance(cam, dict):
        return {"available": False}
    return {
        "available": bool(_int(cam.get("ipcam_dev"))),
        "recording": cam.get("ipcam_record") == "enable",
        "timelapse": cam.get("timelapse") == "enable",
        "resolution": cam.get("resolution") or None,
    }


def decode_light(print_block: Dict[str, Any]) -> Optional[bool]:
    for light in print_block.get("lights_report") or []:
        if light.get("node") == "chamber_light":
            return light.get("mode") == "on"
    return None


def decode_network(print_block: Dict[str, Any]) -> Dict[str, Any]:
    infos = (print_block.get("net") or {}).get("info") or []
    first = next((i for i in infos if _int(i.get("ip"))), None)
    dbm = parse_dbm(print_block.get("wifi_signal"))
    return {
        "ip": decode_ipv4(first.get("ip")) if first else None,
        "mask": decode_ipv4(first.get("mask")) if first else None,
        "wifi_dbm": dbm,
        "wifi_quality": wifi_quality(dbm),
    }


# --------------------------------------------------------------------------
# entry points
# --------------------------------------------------------------------------
def build_dashboard(
    printer_id: int,
    print_block: Dict[str, Any],
    info: Optional[Dict[str, Any]] = None,
    connected: bool = False,
) -> Dict[str, Any]:
    """Builds the structured dashboard payload from raw MQTT blocks."""
    info = info or {}
    if not print_block or not any(k in print_block for k in ("gcode_state", "nozzle_temper", "bed_temper")):
        return {
            "printer_id": printer_id, "available": False, "connected": connected,
            "source": SOURCE_TAG,
            "reason": "Принтер ещё не прислал телеметрию. Нет связи или идёт первичная синхронизация.",
        }

    ota = _module_by_name(info, "ota") or {}
    model_name = ota.get("product_name") or None
    gcode_state = str(print_block.get("gcode_state") or "").upper() or None
    stage = _int(print_block.get("stg_cur"))
    speed_level = _int(print_block.get("spd_lvl"))
    error_code = _int(print_block.get("print_error")) or 0
    has_chamber = bool(model_name) and any(m in model_name.upper() for m in CHAMBER_SENSOR_MODELS)
    nozzle_type = print_block.get("nozzle_type")
    remaining = _int(print_block.get("mc_remaining_time"))
    running = gcode_state in ("RUNNING", "PREPARE", "PAUSE")

    return {
        "printer_id": printer_id,
        "available": True,
        "connected": connected,
        "source": SOURCE_TAG,
        "last_seen": print_block.get("last_seen"),
        "generated_at": datetime.now(timezone.utc).isoformat(),
        "device": {
            "model": model_name,
            "serial": ota.get("sn"),
            "firmware": ota.get("sw_ver"),
            "lifecycle": print_block.get("lifecycle"),
        },
        "state": {
            "gcode_state": gcode_state,
            "label": GCODE_STATES.get(gcode_state or "", gcode_state),
            "print_type": print_block.get("print_type"),
            "stage_code": stage,
            "stage_label": STAGES.get(stage) if stage is not None else None,
            "error": {"code": f"{error_code >> 16:04X}-{error_code & 0xFFFF:04X}", "raw": error_code} if error_code else None,
        },
        "job": {
            "name": print_block.get("subtask_name") or print_block.get("gcode_file") or None,
            "file": print_block.get("gcode_file") or None,
            "progress": _round(print_block.get("mc_percent")),
            "layer": _int(print_block.get("layer_num")),
            "total_layers": _int(print_block.get("total_layer_num")),
            "remaining_minutes": remaining if running else None,
            "task_id": print_block.get("task_id") or None,
            "speed_level": speed_level,
            "speed_label": SPEED_LEVELS.get(speed_level) if speed_level is not None else None,
            "speed_percent": _int(print_block.get("spd_mag")),
        },
        "temperatures": {
            "nozzle": {"current": _round(print_block.get("nozzle_temper")), "target": _round(print_block.get("nozzle_target_temper"))},
            "bed": {"current": _round(print_block.get("bed_temper")), "target": _round(print_block.get("bed_target_temper"))},
            "chamber": {
                "available": has_chamber,
                "current": _round(print_block.get("chamber_temper")) if has_chamber else None,
            },
        },
        "fans": {
            "part": fan_percent(print_block.get("cooling_fan_speed")),
            "aux": fan_percent(print_block.get("big_fan1_speed")),
            "chamber": fan_percent(print_block.get("big_fan2_speed")),
            "heatbreak": fan_percent(print_block.get("heatbreak_fan_speed")),
        },
        "hardware": {
            "nozzle_diameter": _round(print_block.get("nozzle_diameter"), 2),
            "nozzle_type": nozzle_type,
            "nozzle_type_label": NOZZLE_TYPES.get(nozzle_type, nozzle_type),
            "k_factor": _round(print_block.get("k"), 4),
            "sdcard": print_block.get("sdcard") if isinstance(print_block.get("sdcard"), bool) else None,
            "light_on": decode_light(print_block),
        },
        "camera": decode_camera(print_block),
        "network": decode_network(print_block),
        "flags": decode_flags(print_block.get("home_flag")),
        "ams": decode_ams(print_block),
        "external_spool": decode_external_spool(print_block),
        "hms": decode_hms(print_block),
        "firmware": decode_firmware(info, print_block),
    }


def build_raw_view(print_block: Dict[str, Any], info: Optional[Dict[str, Any]]) -> Dict[str, Any]:
    """Flat key/value listing of everything the printer reported (secrets masked)."""
    fields = {f"print.{k}": v for k, v in flatten(print_block).items()}
    fields.update({f"info.{k}": v for k, v in flatten(info or {}).items()})
    return {"count": len(fields), "fields": fields}
