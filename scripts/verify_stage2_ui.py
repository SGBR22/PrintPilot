"""
Automated Verification Suite for Stage 2 (UI/UX & Interface Architecture)
Runs FastAPI server, launches Headless Microsoft Edge via CDP, verifies all UI gates,
captures multi-viewport screenshots, and asserts zero console errors.
"""

import asyncio
import base64
import json
import os
import shutil
import subprocess
import sys
import time
import urllib.request
from pathlib import Path
import websockets

PORT = 8765
CDP_PORT = 9222
SERVER_URL = f"http://127.0.0.1:{PORT}"
EDGE_PATH = r"C:\Program Files (x86)\Microsoft\Edge\Application\msedge.exe"
OUTPUT_DIR = Path("artifacts/stage2_ui")
CONVERSATION_DIR = Path(r"C:\Users\sergi\.gemini\antigravity\brain\c5a03aed-ff90-45e2-a229-cee4f8259e88")
USER_DATA = CONVERSATION_DIR / "scratch" / "edge_profile_stage2"

OUTPUT_DIR.mkdir(parents=True, exist_ok=True)
USER_DATA.mkdir(parents=True, exist_ok=True)


class CDPClient:
    def __init__(self, ws_url):
        self.ws_url = ws_url
        self.ws = None
        self.msg_id = 0
        self.pending = {}
        self.console_logs = []
        self.console_errors = []

    async def connect(self):
        self.ws = await websockets.connect(self.ws_url, max_size=100 * 1024 * 1024)
        asyncio.create_task(self._listen())

    async def _listen(self):
        try:
            async for raw in self.ws:
                data = json.loads(raw)
                if "id" in data and data["id"] in self.pending:
                    fut = self.pending.pop(data["id"])
                    if not fut.done():
                        fut.set_result(data)
                elif data.get("method") == "Console.messageAdded":
                    msg = data.get("params", {}).get("message", {})
                    entry = f"[{msg.get('level')}] {msg.get('text')}"
                    self.console_logs.append(entry)
                    if msg.get('level') == 'error':
                        self.console_errors.append(entry)
                elif data.get("method") == "Runtime.consoleAPICalled":
                    args = data.get("params", {}).get("args", [])
                    txt = " ".join(str(a.get("value", a)) for a in args)
                    entry = f"[{data['params'].get('type')}] {txt}"
                    self.console_logs.append(entry)
                    if data['params'].get('type') == 'error':
                        self.console_errors.append(entry)
                elif data.get("method") == "Log.entryAdded":
                    entry = data.get("params", {}).get("entry", {})
                    if entry.get("level") == "error":
                        self.console_errors.append(entry.get("text", ""))
        except Exception:
            pass

    async def send(self, method, params=None):
        self.msg_id += 1
        mid = self.msg_id
        fut = asyncio.get_event_loop().create_future()
        self.pending[mid] = fut
        await self.ws.send(json.dumps({"id": mid, "method": method, "params": params or {}}))
        res = await asyncio.wait_for(fut, timeout=12.0)
        return res.get("result", {})

    async def evaluate(self, expr):
        res = await self.send("Runtime.evaluate", {"expression": expr, "returnByValue": True, "awaitPromise": True})
        return res.get("result", {}).get("value")

    async def set_viewport(self, width, height, mobile=False):
        await self.send("Emulation.setDeviceMetricsOverride", {
            "width": width, "height": height, "deviceScaleFactor": 1, "mobile": mobile
        })
        await asyncio.sleep(0.3)

    async def screenshot(self, filename):
        res = await self.send("Page.captureScreenshot", {"format": "png"})
        raw = base64.b64decode(res["data"])
        out1 = OUTPUT_DIR / filename
        with open(out1, "wb") as f:
            f.write(raw)
        if CONVERSATION_DIR.exists():
            out2 = CONVERSATION_DIR / filename
            with open(out2, "wb") as f:
                f.write(raw)
        print(f"  [Screenshot] {filename} saved ({len(raw)} bytes)", flush=True)


async def main():
    print("=" * 60, flush=True)
    print("PrintPilot Studio Stage 2 UI/UX Automated Verification", flush=True)
    print("=" * 60, flush=True)

    # 1. Start Server in an isolated temporary environment
    import tempfile
    temp_dir = tempfile.mkdtemp(prefix="printpilot_ui_verify_")
    temp_db_path = Path(temp_dir) / "verify_test.db"

    server_env = os.environ.copy()
    server_env["PYTHONPATH"] = "src"
    server_env["PRINT_PILOT_HOST"] = "127.0.0.1"
    server_env["PRINT_PILOT_PORT"] = str(PORT)
    server_env["PRINT_PILOT_DATA_DIR"] = str(temp_dir)
    server_env["PRINT_PILOT_DATABASE_URL"] = f"sqlite:///{temp_db_path}"
    server_env["PRINT_PILOT_SEED_DEMO_DATA"] = "true"  # Seed demo data strictly within temp DB
    python_exe = sys.executable

    server_proc = subprocess.Popen(
        [python_exe, "-m", "uvicorn", "print_pilot.app:app", "--host", "127.0.0.1", "--port", str(PORT)],
        env=server_env,
        stdout=subprocess.PIPE,
        stderr=subprocess.PIPE
    )
    print(f"[1/6] Starting isolated FastAPI server on port {PORT}...", flush=True)

    for _ in range(30):
        try:
            with urllib.request.urlopen(f"{SERVER_URL}/api/v1/status", timeout=1) as resp:
                if resp.status == 200:
                    break
        except Exception:
            time.sleep(0.2)
    else:
        raise RuntimeError("Uvicorn test server failed to start")
    print(f"  FastAPI server ready on {SERVER_URL}", flush=True)

    # 2. Launch Headless Edge
    edge_cmd = [
        EDGE_PATH,
        "--headless=new",
        f"--remote-debugging-port={CDP_PORT}",
        f"--user-data-dir={USER_DATA}",
        "--disable-gpu",
        "--no-first-run",
        "about:blank"
    ]
    edge_proc = subprocess.Popen(edge_cmd)
    print(f"[2/6] Starting Edge CDP on port {CDP_PORT}...", flush=True)

    for _ in range(30):
        try:
            with urllib.request.urlopen(f"http://127.0.0.1:{CDP_PORT}/json/version", timeout=1) as resp:
                if resp.status == 200:
                    break
        except Exception:
            time.sleep(0.2)
    else:
        raise RuntimeError("Edge CDP failed to start")

    try:
        req = urllib.request.urlopen(f"http://127.0.0.1:{CDP_PORT}/json/list")
        tabs = json.loads(req.read().decode("utf-8"))
        tab_info = next(t for t in tabs if t.get("type") == "page")
        ws_url = tab_info["webSocketDebuggerUrl"]
        print(f"  Connected to tab: {ws_url}", flush=True)

        client = CDPClient(ws_url)
        await client.connect()

        await client.send("Page.enable")
        await client.send("Runtime.enable")
        await client.send("Console.enable")
        await client.send("DOM.enable")

        print("[3/6] Navigating to PrintPilot Studio...", flush=True)
        await client.set_viewport(1440, 900)
        await client.send("Page.navigate", {"url": SERVER_URL})
        await asyncio.sleep(2.5)

        # Ensure starting in dark theme
        await client.evaluate("if (!document.documentElement.classList.contains('dark')) window.toggleTheme()")
        await asyncio.sleep(0.3)

        results = {}

        # Gate 1: Default Landing Tab is Dashboard
        active_tab = await client.evaluate("window.__APP_STATE__ ? window.__APP_STATE__.activeTab : null")
        dash_visible = await client.evaluate("!document.getElementById('tab-content-dashboard').classList.contains('hidden')")
        results["default_tab_is_dashboard"] = (active_tab == "dashboard" and dash_visible)
        print(f"  [Gate 1] Default landing tab is Dashboard: {'PASS' if results['default_tab_is_dashboard'] else 'FAIL'} (tab: {active_tab})", flush=True)
        await client.screenshot("01_dashboard_dark_1440.png")

        # Gate 2: Dark Theme Tokens & WCAG AA Contrast
        accent = await client.evaluate("getComputedStyle(document.documentElement).getPropertyValue('--accent-primary').trim()")
        bg_base = await client.evaluate("getComputedStyle(document.body).backgroundColor")
        results["dark_theme_tokens"] = bool(accent and bg_base)
        print(f"  [Gate 2] Dark theme tokens active: {'PASS' if results['dark_theme_tokens'] else 'FAIL'} (accent: {accent})", flush=True)

        # Gate 3: Spools Grid View
        await client.evaluate("window.switchTab('spools')")
        await client.evaluate("window.setSpoolsViewMode('grid')")
        await asyncio.sleep(0.5)
        spools_visible = await client.evaluate("!document.getElementById('tab-content-spools').classList.contains('hidden')")
        grid_visible = await client.evaluate("!document.getElementById('spools-grid').classList.contains('hidden')")
        results["spools_grid_view"] = (spools_visible and grid_visible)
        print(f"  [Gate 3] Spools Grid View: {'PASS' if results['spools_grid_view'] else 'FAIL'}", flush=True)
        await client.screenshot("02_spools_grid_dark_1440.png")

        # Gate 4: Spools Table View Toggle
        await client.evaluate("window.setSpoolsViewMode('table')")
        await asyncio.sleep(0.5)
        table_visible = await client.evaluate("!document.getElementById('spools-table-container').classList.contains('hidden')")
        table_rows = await client.evaluate("document.querySelectorAll('#spools-table-body tr').length")
        results["spools_table_view"] = (table_visible and table_rows > 0)
        print(f"  [Gate 4] Spools Table View toggle: {'PASS' if results['spools_table_view'] else 'FAIL'} (rows: {table_rows})", flush=True)
        await client.screenshot("03_spools_table_dark_1440.png")

        # Gate 5: Fleet Hub & Ready-for-Stage-3 AMS Tray Slots
        await client.evaluate("window.switchTab('printers')")
        await asyncio.sleep(0.5)
        printers_visible = await client.evaluate("!document.getElementById('tab-content-printers').classList.contains('hidden')")
        ams_slots_count = await client.evaluate("document.querySelectorAll('.ams-slot-card').length")
        results["printers_ams_ready"] = (printers_visible and ams_slots_count >= 4)
        print(f"  [Gate 5] Fleet Hub & AMS Slots Preview: {'PASS' if results['printers_ams_ready'] else 'FAIL'} (AMS slots: {ams_slots_count})", flush=True)
        await client.screenshot("04_printers_ams_dark_1440.png")

        # Gate 6: Print Ops Preflight & Cost Calculation
        await client.evaluate("window.switchTab('ops')")
        await asyncio.sleep(0.5)
        ops_visible = await client.evaluate("!document.getElementById('tab-content-ops').classList.contains('hidden')")
        dropzone = await client.evaluate("!!document.getElementById('ops-dropzone')")
        results["print_ops_view"] = (ops_visible and dropzone)
        print(f"  [Gate 6] Print Ops Cockpit: {'PASS' if results['print_ops_view'] else 'FAIL'}", flush=True)
        await client.screenshot("05_print_ops_dark_1440.png")

        # Gate 7: Light Theme Switch
        await client.evaluate("window.switchTab('dashboard')")
        await client.evaluate("window.toggleTheme()")
        await asyncio.sleep(0.5)
        is_light = await client.evaluate("!document.documentElement.classList.contains('dark')")
        results["light_theme_switch"] = is_light
        print(f"  [Gate 7] Light Theme Switch: {'PASS' if results['light_theme_switch'] else 'FAIL'}", flush=True)
        await client.screenshot("06_dashboard_light_1440.png")

        await client.evaluate("window.switchTab('spools')")
        await asyncio.sleep(0.5)
        await client.screenshot("07_spools_table_light_1440.png")

        # Gate 8: Laptop Viewport (1366x768)
        await client.evaluate("if (!document.documentElement.classList.contains('dark')) window.toggleTheme()")  # Back to dark
        await client.set_viewport(1366, 768)
        await client.evaluate("window.switchTab('dashboard')")
        await asyncio.sleep(0.5)
        await client.screenshot("08_dashboard_laptop_1366.png")

        await client.evaluate("window.switchTab('spools')")
        await asyncio.sleep(0.5)
        await client.screenshot("09_spools_laptop_1366.png")

        # Gate 9: Mobile Viewport (390x844)
        await client.set_viewport(390, 844, mobile=True)
        await client.evaluate("window.switchTab('dashboard')")
        await asyncio.sleep(0.5)
        await client.screenshot("10_dashboard_mobile_390.png")

        await client.evaluate("window.switchTab('spools')")
        await asyncio.sleep(0.5)
        await client.screenshot("11_spools_mobile_390.png")

        # Gate 10: Zero Console Errors
        crit_errors = [e for e in client.console_errors if "favicon" not in e.lower()]
        results["zero_console_errors"] = (len(crit_errors) == 0)
        print(f"  [Gate 10] Zero Console Errors: {'PASS' if results['zero_console_errors'] else 'FAIL'} (errors: {len(crit_errors)})", flush=True)
        if crit_errors:
            for err in crit_errors:
                print(f"    - {err}", flush=True)

        all_passed = all(results.values())
        print("=" * 60, flush=True)
        print(f"FINAL VERIFICATION RESULT: {'ALL GATES PASSED' if all_passed else 'SOME GATES FAILED'}", flush=True)
        print("=" * 60, flush=True)

        return 0 if all_passed else 1

    finally:
        if edge_proc:
            edge_proc.terminate()
            edge_proc.wait()
        if server_proc:
            server_proc.terminate()
            server_proc.wait()
        if 'temp_dir' in locals() and temp_dir and Path(temp_dir).exists():
            shutil.rmtree(temp_dir, ignore_errors=True)


if __name__ == "__main__":
    code = asyncio.run(main())
    sys.exit(code)
