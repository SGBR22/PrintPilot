import os
from pathlib import Path
from pydantic import BaseModel

# Zero-Proxy Loopback Shield: ensure local loopback bypasses any VPN / system proxy
os.environ["NO_PROXY"] = "127.0.0.1,localhost,::1"
os.environ["no_proxy"] = "127.0.0.1,localhost,::1"
os.environ["WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS"] = (
    "--proxy-bypass-list=<-loopback>;127.0.0.1;localhost;::1"
)


BASE_DIR = Path(__file__).resolve().parent.parent.parent
DEFAULT_DATA_DIR = BASE_DIR / "data" if (BASE_DIR / "pyproject.toml").exists() else Path(os.getenv("LOCALAPPDATA", str(Path.home() / ".local" / "share"))) / "PrintPilot"
DATA_DIR = Path(os.getenv("PRINT_PILOT_DATA_DIR", str(DEFAULT_DATA_DIR)))
DATA_DIR.mkdir(parents=True, exist_ok=True)

DEFAULT_DATABASE_URL = f"sqlite:///{DATA_DIR / 'print_pilot.db'}"


class Settings(BaseModel):
    app_name: str = "PrintPilot"
    app_version: str = "0.4.2"
    environment: str = os.getenv("PRINT_PILOT_ENV", "production")
    host: str = os.getenv("PRINT_PILOT_HOST", "127.0.0.1")
    port: int = int(os.getenv("PRINT_PILOT_PORT", "8000"))
    database_url: str = os.getenv("PRINT_PILOT_DATABASE_URL", DEFAULT_DATABASE_URL)
    seed_demo_data: bool = os.getenv("PRINT_PILOT_SEED_DEMO_DATA", "").casefold() in {
        "1",
        "true",
        "yes",
        "on",
    }
    trusted_proxy_ips: list[str] = [
        address.strip()
        for address in os.getenv("PRINT_PILOT_TRUSTED_PROXY_IPS", "").split(",")
        if address.strip()
    ]
    static_dir: Path = Path(__file__).resolve().parent / "static"


settings = Settings()
