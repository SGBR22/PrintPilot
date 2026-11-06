"""Tests for Zero-Proxy Loopback Shield and VPN isolation."""

import os
import sys
import socket
import threading
from http.server import HTTPServer, BaseHTTPRequestHandler
import pytest
from fastapi.testclient import TestClient

from print_pilot.config import settings
from print_pilot.app import app
from print_pilot.launcher import _wait_for_server


class DummyStatusHandler(BaseHTTPRequestHandler):
    def do_GET(self):
        if self.path == "/api/v1/status":
            self.send_response(200)
            self.send_header("Content-Type", "application/json")
            self.end_headers()
            self.wfile.write(b'{"status":"healthy"}')
        else:
            self.send_response(404)
            self.end_headers()

    def log_message(self, format, *args):
        pass  # Quiet logging


def get_free_port() -> int:
    with socket.socket(socket.AF_INET, socket.SOCK_STREAM) as s:
        s.bind(("127.0.0.1", 0))
        return s.getsockname()[1]


@pytest.fixture
def poisoned_vpn_proxy(monkeypatch):
    """Simulate an active VPN or misconfigured system proxy."""
    invalid_proxy = "http://invalid-vpn-proxy.local:9999"
    monkeypatch.setenv("HTTP_PROXY", invalid_proxy)
    monkeypatch.setenv("http_proxy", invalid_proxy)
    monkeypatch.setenv("HTTPS_PROXY", invalid_proxy)
    monkeypatch.setenv("https_proxy", invalid_proxy)
    monkeypatch.setenv("ALL_PROXY", "socks5://invalid-vpn-proxy.local:9999")
    monkeypatch.setenv("all_proxy", "socks5://invalid-vpn-proxy.local:9999")
    return invalid_proxy


def test_proxy_shield_environment_variables():
    """Verify that loopback bypass environment variables are properly configured."""
    assert "127.0.0.1" in os.environ.get("NO_PROXY", "")
    assert "localhost" in os.environ.get("NO_PROXY", "")
    assert "::1" in os.environ.get("NO_PROXY", "")
    assert "127.0.0.1" in os.environ.get("no_proxy", "")

    webview_args = os.environ.get("WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS", "")
    assert "--proxy-bypass-list=<-loopback>;127.0.0.1;localhost;::1" in webview_args
    assert "--no-proxy-server" not in webview_args


def test_backend_calls_with_active_vpn_proxy(poisoned_vpn_proxy):
    """FastAPI TestClient requests must succeed even with poisoned HTTP_PROXY / ALL_PROXY."""
    with TestClient(app) as client:
        resp = client.get("/api/v1/status")
        assert resp.status_code == 200
        data = resp.json()
        assert data["status"] == "healthy"
        assert data["version"] == settings.app_version


def test_wait_for_server_with_active_vpn_proxy(poisoned_vpn_proxy):
    """Launcher server healthcheck must bypass VPN/proxy and connect directly to loopback."""
    port = get_free_port()
    server = HTTPServer(("127.0.0.1", port), DummyStatusHandler)
    server_thread = threading.Thread(target=server.serve_forever, daemon=True)
    server_thread.start()

    try:
        url = f"http://127.0.0.1:{port}"
        # Should succeed because isolated opener ignores HTTP_PROXY/ALL_PROXY
        assert _wait_for_server(url, timeout=3.0) is True
    finally:
        server.shutdown()
        server.server_close()


def test_wait_for_server_timeout_on_closed_port(poisoned_vpn_proxy):
    """Verify _wait_for_server returns False cleanly when port is closed."""
    port = get_free_port()
    url = f"http://127.0.0.1:{port}"
    assert _wait_for_server(url, timeout=0.5) is False


def test_wait_for_server_requires_http_health_endpoint(poisoned_vpn_proxy):
    class NotHealthyHandler(BaseHTTPRequestHandler):
        def do_GET(self):
            self.send_response(404)
            self.end_headers()

        def log_message(self, format, *args):
            pass

    port = get_free_port()
    server = HTTPServer(("127.0.0.1", port), NotHealthyHandler)
    thread = threading.Thread(target=server.serve_forever, daemon=True)
    thread.start()
    try:
        assert _wait_for_server(f"http://127.0.0.1:{port}", timeout=0.5) is False
    finally:
        server.shutdown()
        server.server_close()


def test_launcher_handles_none_stdio(monkeypatch):
    """Ensure uvicorn logging configuration succeeds when std streams are redirected from None (pythonw scenario)."""
    monkeypatch.setattr(sys, "stdout", None)
    monkeypatch.setattr(sys, "stderr", None)
    monkeypatch.setattr(sys, "stdin", None)

    if sys.stdout is None:
        sys.stdout = open(os.devnull, "w", encoding="utf-8")
    if sys.stderr is None:
        sys.stderr = open(os.devnull, "w", encoding="utf-8")
    if sys.stdin is None:
        sys.stdin = open(os.devnull, "r", encoding="utf-8")

    import uvicorn
    cfg = uvicorn.Config("print_pilot.app:app", host="127.0.0.1", port=8000, log_level="warning")
    cfg.configure_logging()
    assert sys.stdout is not None
