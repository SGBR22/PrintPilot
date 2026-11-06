"""Atomic persistence of workshop preferences; secrets stay in notification settings."""
import json
import os
import tempfile
from pathlib import Path
from print_pilot.config import DATA_DIR
from print_pilot.core.models import WorkshopSettings

SETTINGS_FILE = DATA_DIR / "workshop.json"


def atomic_json(path: Path, data: dict) -> None:
    path.parent.mkdir(parents=True, exist_ok=True)
    fd, name = tempfile.mkstemp(prefix=path.stem, suffix=".tmp", dir=path.parent)
    try:
        with os.fdopen(fd, "w", encoding="utf-8") as stream:
            json.dump(data, stream, ensure_ascii=False, indent=2)
            stream.flush()
            os.fsync(stream.fileno())
        os.replace(name, path)
    finally:
        if os.path.exists(name):
            os.unlink(name)


def load_workshop_settings() -> WorkshopSettings:
    if not SETTINGS_FILE.exists():
        return WorkshopSettings()
    return WorkshopSettings.model_validate_json(SETTINGS_FILE.read_text(encoding="utf-8"))


def save_workshop_settings(value: WorkshopSettings) -> WorkshopSettings:
    atomic_json(SETTINGS_FILE, value.model_dump())
    return value
