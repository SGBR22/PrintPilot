"""Native Desktop Launcher for PrintPilot.

Runs the FastAPI backend in a background daemon thread and displays the
modern Obsidian Dark UI in a dedicated native desktop window via pywebview (Edge WebView2).
When the window is closed, the application terminates cleanly.
"""

import os
import sys
import json

# Fix pythonw.exe None streams causing logging / uvicorn crashes
if sys.stdout is None:
    sys.stdout = open(os.devnull, "w", encoding="utf-8")
if sys.stderr is None:
    sys.stderr = open(os.devnull, "w", encoding="utf-8")
if sys.stdin is None:
    sys.stdin = open(os.devnull, "r", encoding="utf-8")

# Zero-Proxy Loopback Shield: ensure local loopback bypasses any VPN / system proxy
os.environ["NO_PROXY"] = "127.0.0.1,localhost,::1"
os.environ["no_proxy"] = "127.0.0.1,localhost,::1"
os.environ["WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS"] = (
    "--proxy-bypass-list=<-loopback>;127.0.0.1;localhost;::1"
)

from pathlib import Path
import threading
import time
import urllib.request
import uvicorn
from print_pilot.config import settings


class UvicornServer(uvicorn.Server):
    """Custom server class avoiding main-thread signal handler registration."""

    def install_signal_handlers(self) -> None:
        pass


def _run_uvicorn():
    try:
        config = uvicorn.Config(
            "print_pilot.app:app",
            host=settings.host,
            port=settings.port,
            reload=False,
            log_level="warning",
        )
        server = UvicornServer(config=config)
        server.run()
    except Exception as exc:
        import traceback

        data_dir = Path(__file__).resolve().parent.parent.parent / "data"
        data_dir.mkdir(parents=True, exist_ok=True)
        log_file = data_dir / "server_error.log"
        with open(log_file, "a", encoding="utf-8") as f:
            f.write(f"[{time.strftime('%Y-%m-%d %H:%M:%S')}] Uvicorn server crash: {exc}\n")
            traceback.print_exc(file=f)


def _wait_for_server(url: str, timeout: float = 5.0) -> bool:
    start = time.time()
    endpoint = f"{url.rstrip('/')}/api/v1/status"
    proxy_handler = urllib.request.ProxyHandler({})
    opener = urllib.request.build_opener(proxy_handler)

    while time.time() - start < timeout:
        try:
            req = urllib.request.Request(endpoint)
            with opener.open(req, timeout=0.3) as resp:
                if resp.status == 200:
                    payload = json.loads(resp.read().decode("utf-8"))
                    if payload.get("status") == "healthy":
                        return True
        except Exception:
            pass

        time.sleep(0.05)
    return False


def start_app():
    url = f"http://{settings.host}:{settings.port}"
    print("=" * 60)
    print(f"  PrintPilot v{settings.app_version} — 3D Printing Cockpit")
    print("  Starting native application window...")
    print(f"  Backend server URL: {url}")
    print("=" * 60)

    server_thread = threading.Thread(target=_run_uvicorn, daemon=True)
    server_thread.start()

    is_online = _wait_for_server(url)
    if not is_online:
        print("[!] Warning: server took too long to report healthy. Proceeding anyway.")

    try:
        import webview

        window = webview.create_window(
            title=f"PrintPilot v{settings.app_version} — 3D Printing Workshop Cockpit",
            url=url,
            width=1360,
            height=860,
            min_size=(1180, 760),
            background_color="#0B0F17",
            text_select=False,
            confirm_close=False,
        )
        # Start native desktop window event loop on main thread
        webview.start(debug=False)
        sys.exit(0)
    except Exception as exc:
        print(f"[!] pywebview desktop window could not be initialized: {exc}")
        print("[*] Opening in system browser as fallback...")
        import webbrowser

        webbrowser.open(url)
        try:
            while True:
                time.sleep(1)
        except KeyboardInterrupt:
            sys.exit(0)


if __name__ == "__main__":
    start_app()
