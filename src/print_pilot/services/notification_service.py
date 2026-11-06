"""Notification Service for Telegram Bot API and Generic Webhooks.

Provides dispatch for:
- Print job completion
- Maintenance task overdue alerts
- Spool depletion alerts (< 150g)
- Test pings
All outbound HTTP calls use the Zero-Proxy Shield to bypass local VPN/system proxy anomalies.
"""

from datetime import datetime, timezone
from html import escape
import json
from pathlib import Path
from typing import Optional, Dict, Any
import urllib.request
import urllib.error
from pydantic import ValidationError

from print_pilot.services.settings_service import atomic_json
from print_pilot.config import DATA_DIR
from print_pilot.core.models import NotificationSettings, utc_now

SETTINGS_FILE = DATA_DIR / "notifications.json"


def _get_isolated_opener() -> urllib.request.OpenerDirector:
    """Builds a urllib opener bypassing any system or VPN proxy."""
    return urllib.request.build_opener(urllib.request.ProxyHandler({}))


def load_notification_settings() -> NotificationSettings:
    """Loads notification settings from data/notifications.json or returns defaults."""
    if not SETTINGS_FILE.exists():
        return NotificationSettings()
    try:
        with SETTINGS_FILE.open("r", encoding="utf-8") as f:
            data = json.load(f)
        return NotificationSettings.model_validate(data)
    except (OSError, json.JSONDecodeError, ValidationError) as exc:
        raise RuntimeError(
            f"Could not load notification settings from {SETTINGS_FILE.name}"
        ) from exc


def save_notification_settings(settings: NotificationSettings) -> NotificationSettings:
    """Persists notification settings to data/notifications.json."""
    DATA_DIR.mkdir(parents=True, exist_ok=True)
    atomic_json(SETTINGS_FILE, settings.model_dump())
    return settings


def send_telegram_notification(
    bot_token: str,
    chat_id: str,
    message_html: str,
    timeout: float = 5.0,
) -> Dict[str, Any]:
    """Sends an HTML formatted message via Telegram Bot API sendMessage."""
    if not bot_token or not chat_id:
        return {"success": False, "error": "Telegram bot_token or chat_id is missing"}

    url = f"https://api.telegram.org/bot{bot_token}/sendMessage"
    payload = {
        "chat_id": chat_id,
        "text": message_html,
        "parse_mode": "HTML",
        "disable_web_page_preview": True,
    }
    raw_data = json.dumps(payload).encode("utf-8")
    req = urllib.request.Request(
        url,
        data=raw_data,
        headers={"Content-Type": "application/json", "User-Agent": "PrintPilot-Notifier/0.3.0"},
        method="POST",
    )
    opener = _get_isolated_opener()
    try:
        with opener.open(req, timeout=timeout) as resp:
            resp_data = json.loads(resp.read().decode("utf-8"))
            return {"success": True, "result": resp_data}
    except urllib.error.HTTPError as e:
        body = e.read().decode("utf-8", errors="replace")
        return {"success": False, "status_code": e.code, "error": body}
    except Exception as e:
        return {"success": False, "error": str(e)}


import ipaddress
import urllib.parse


def is_safe_webhook_url(url: str) -> bool:
    """Validates webhook URL to prevent SSRF against cloud metadata or invalid schemes."""
    try:
        parsed = urllib.parse.urlparse(url)
        if parsed.scheme not in ("http", "https"):
            return False
        if not parsed.hostname:
            return False
        clean_host = parsed.hostname.strip("[]")
        try:
            ip = ipaddress.ip_address(clean_host)
            if ip.is_link_local or ip.is_multicast or ip.is_reserved:
                return False
        except ValueError:
            lower = clean_host.lower()
            if "169.254." in lower or lower in ("metadata.google.internal", "instance-data", "metadata"):
                return False
        return True
    except Exception:
        return False


def send_webhook_notification(
    webhook_url: str,
    event_type: str,
    payload: Dict[str, Any],
    timeout: float = 5.0,
) -> Dict[str, Any]:
    """Dispatches a generic webhook event with JSON payload."""
    if not webhook_url:
        return {"success": False, "error": "Webhook URL is missing"}
    if not is_safe_webhook_url(webhook_url):
        return {"success": False, "error": "Disallowed or invalid webhook URL"}

    body = {
        "event": event_type,
        "timestamp": utc_now().isoformat(),
        "payload": payload,
    }
    raw_data = json.dumps(body).encode("utf-8")
    req = urllib.request.Request(
        webhook_url,
        data=raw_data,
        headers={"Content-Type": "application/json", "User-Agent": "PrintPilot-Notifier/0.3.0"},
        method="POST",
    )
    opener = _get_isolated_opener()
    try:
        with opener.open(req, timeout=timeout) as resp:
            status = resp.status
            return {"success": True, "status_code": status}
    except urllib.error.HTTPError as e:
        return {"success": False, "status_code": e.code, "error": str(e)}
    except Exception as e:
        return {"success": False, "error": str(e)}


def notify_print_complete(
    job_data: Dict[str, Any],
    notification_settings: Optional[NotificationSettings] = None,
) -> Dict[str, Any]:
    """Dispatches print completion alerts to configured notification channels."""
    settings = notification_settings or load_notification_settings()
    if not settings.notify_on_complete:
        return {"skipped": True, "reason": "notify_on_complete is disabled"}

    job_name = escape(str(job_data.get("job_name", "Unknown Job")))
    printer_name = escape(str(job_data.get("printer_name", "Printer")))
    duration = float(job_data.get("print_duration_hours", 0.0))
    weight = float(job_data.get("weight_used_grams", 0.0))
    cost = float(job_data.get("cost_total", 0.0))

    html_message = (
        f"🚀 <b>Print Complete!</b>\n\n"
        f"<b>Job:</b> <code>{job_name}</code>\n"
        f"<b>Printer:</b> {printer_name}\n"
        f"<b>Duration:</b> {duration:.2f} h\n"
        f"<b>Filament:</b> {weight:.1f} g\n"
        f"<b>Total Cost:</b> {cost:.2f} {escape(str(job_data.get('currency', 'RUB')))}"
    )

    results: Dict[str, Any] = {}
    if settings.telegram_enabled and settings.telegram_bot_token and settings.telegram_chat_id:
        results["telegram"] = send_telegram_notification(
            settings.telegram_bot_token,
            settings.telegram_chat_id,
            html_message,
        )

    if settings.webhook_enabled and settings.webhook_url:
        results["webhook"] = send_webhook_notification(
            settings.webhook_url,
            event_type="print_complete",
            payload=job_data,
        )

    return results


def notify_maintenance_overdue(
    printer_name: str,
    task_title: str,
    notification_settings: Optional[NotificationSettings] = None,
) -> Dict[str, Any]:
    """Dispatches maintenance overdue warnings to configured notification channels."""
    settings = notification_settings or load_notification_settings()
    if not settings.notify_on_maint:
        return {"skipped": True, "reason": "notify_on_maint is disabled"}

    html_message = (
        f"⚠️ <b>Maintenance Alert: Overdue!</b>\n\n"
        f"<b>Printer:</b> {escape(str(printer_name))}\n"
        f"<b>Task:</b> <code>{escape(str(task_title))}</code>\n"
        f"Service interval exceeded. Please perform scheduled maintenance."
    )

    results: Dict[str, Any] = {}
    if settings.telegram_enabled and settings.telegram_bot_token and settings.telegram_chat_id:
        results["telegram"] = send_telegram_notification(
            settings.telegram_bot_token,
            settings.telegram_chat_id,
            html_message,
        )

    if settings.webhook_enabled and settings.webhook_url:
        results["webhook"] = send_webhook_notification(
            settings.webhook_url,
            event_type="maintenance_overdue",
            payload={"printer_name": printer_name, "task_title": task_title},
        )

    return results


def notify_spool_depleted(
    spool_name: str,
    remaining_grams: float,
    notification_settings: Optional[NotificationSettings] = None,
) -> Dict[str, Any]:
    """Dispatches low filament / spool depletion warnings (< 150g)."""
    settings = notification_settings or load_notification_settings()
    if not settings.notify_on_depleted:
        return {"skipped": True, "reason": "notify_on_depleted is disabled"}

    html_message = (
        f"🧵 <b>Filament Alert: Low Spool!</b>\n\n"
        f"<b>Spool:</b> {escape(str(spool_name))}\n"
        f"<b>Remaining:</b> <b>{remaining_grams:.1f} g</b> (&lt; 150g threshold)\n"
        f"Consider replenishing or preparing a replacement spool."
    )

    results: Dict[str, Any] = {}
    if settings.telegram_enabled and settings.telegram_bot_token and settings.telegram_chat_id:
        results["telegram"] = send_telegram_notification(
            settings.telegram_bot_token,
            settings.telegram_chat_id,
            html_message,
        )

    if settings.webhook_enabled and settings.webhook_url:
        results["webhook"] = send_webhook_notification(
            settings.webhook_url,
            event_type="spool_depleted",
            payload={"spool_name": spool_name, "remaining_grams": remaining_grams},
        )

    return results


def send_test_notification(
    notification_settings: Optional[NotificationSettings] = None,
) -> Dict[str, Any]:
    """Dispatches a test notification to verified Telegram and/or Webhook channels."""
    settings = notification_settings or load_notification_settings()
    html_message = (
        f"🔔 <b>PrintPilot v0.4.2 Test Notification</b>\n\n"
        f"Fleet telemetry & notification channels are operational.\n"
        f"Timestamp: {utc_now().strftime('%Y-%m-%d %H:%M:%S UTC')}"
    )

    results: Dict[str, Any] = {}
    if settings.telegram_enabled:
        results["telegram"] = send_telegram_notification(
            settings.telegram_bot_token,
            settings.telegram_chat_id,
            html_message,
        )
    else:
        results["telegram"] = {"skipped": True, "reason": "Telegram disabled"}

    if settings.webhook_enabled:
        results["webhook"] = send_webhook_notification(
            settings.webhook_url,
            event_type="test_ping",
            payload={"message": "PrintPilot test notification", "timestamp": utc_now().isoformat()},
        )
    else:
        results["webhook"] = {"skipped": True, "reason": "Webhook disabled"}

    return results
