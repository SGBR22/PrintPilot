"""Bambu Lab Cloud REST & Remote MQTT Client for PrintPilot Studio.

Enables full telemetry, AMS state, and print progress monitoring over the Internet
via official Bambu Cloud API and cloud MQTT broker (us.mqtt.bambulab.com:8883),
without requiring printer and host to be on the same local network.
"""

import base64
from datetime import datetime, timezone
import json
import logging
import os
from pathlib import Path
import re
import ssl
import threading
import time
from typing import Any, Callable, Dict, List, Optional
import uuid

import httpx

try:
    import paho.mqtt.client as mqtt
    PAHO_AVAILABLE = True
except ImportError:
    PAHO_AVAILABLE = False

from print_pilot.services.bambu_client import parse_ams_trays

logger = logging.getLogger("print_pilot.bambu_cloud")

BAMBU_CLOUD_URLS = {
    "global": "https://api.bambulab.com",
    "china": "https://api.bambulab.cn",
}

BAMBU_MQTT_HOSTS = {
    "global": "us.mqtt.bambulab.com",
    "china": "cn.mqtt.bambulab.com",
}

DEFAULT_HEADERS = {
    "User-Agent": "BambuStudio/01.09.03.50",
    "Content-Type": "application/json",
    "Accept": "application/json",
}


class BambuCloudAuth:
    """Manages authentication with Bambu Cloud REST API."""

    @staticmethod
    def get_base_url(region: str = "global") -> str:
        return BAMBU_CLOUD_URLS.get(region.lower(), BAMBU_CLOUD_URLS["global"])

    @staticmethod
    def get_mqtt_host(region: str = "global") -> str:
        return BAMBU_MQTT_HOSTS.get(region.lower(), BAMBU_MQTT_HOSTS["global"])

    @staticmethod
    def decode_jwt_claims(token: str) -> Dict[str, Any]:
        """Safely decodes JWT claims payload without external cryptographic libraries."""
        if not token or not isinstance(token, str):
            return {}
        try:
            parts = token.strip().split(".")
            if len(parts) >= 2:
                payload_b64 = parts[1]
                rem = len(payload_b64) % 4
                if rem > 0:
                    payload_b64 += "=" * (4 - rem)
                payload_bytes = base64.urlsafe_b64decode(payload_b64)
                return json.loads(payload_bytes.decode("utf-8", errors="ignore"))
        except Exception:
            pass
        return {}

    @classmethod
    def request_email_verification_code(cls, account: str, region: str = "global", timeout: float = 12.0) -> bool:
        """Triggers Bambu Cloud email verification code dispatch for codeLogin."""
        try:
            base_url = cls.get_base_url(region)
            endpoint = f"{base_url}/v1/user-service/user/sendemail/code"
            with httpx.Client(timeout=timeout) as client:
                resp = client.post(endpoint, headers=DEFAULT_HEADERS, json={"email": account.strip(), "type": "codeLogin"})
            return resp.status_code == 200
        except Exception as exc:
            logger.debug(f"Failed to request Bambu verification code: {exc}")
            return False

    @classmethod
    def login(
        cls,
        account: str,
        password: str,
        code: Optional[str] = None,
        region: str = "global",
        timeout: float = 15.0,
    ) -> Dict[str, Any]:
        """Authenticates with Bambu Cloud using account credentials.

        Supports standard email/password, email verification code, and 2FA.
        """
        base_url = cls.get_base_url(region)
        endpoint = f"{base_url}/v1/user-service/user/login"

        payload: Dict[str, Any] = {
            "account": account.strip(),
        }
        if password:
            payload["password"] = password.strip()
        if code:
            payload["code"] = str(code).strip()

        try:
            with httpx.Client(timeout=timeout) as client:
                resp = client.post(endpoint, headers=DEFAULT_HEADERS, json=payload)

            res_json: Dict[str, Any] = {}
            try:
                res_json = resp.json()
            except Exception:
                pass

            if resp.status_code == 200:
                # 1. Check for Bambu verification code challenge (loginType: verifyCode)
                login_type = res_json.get("loginType")
                if login_type == "verifyCode":
                    if not code:
                        cls.request_email_verification_code(account, region=region)
                    return {
                        "success": False,
                        "requires_code": True,
                        "code_type": "email",
                        "error": "Bambu Lab запросил код подтверждения. Код отправлен на ваш email.",
                    }
                elif login_type == "tfa":
                    return {
                        "success": False,
                        "requires_code": True,
                        "code_type": "tfa",
                        "tfa_key": res_json.get("tfaKey"),
                        "error": "Требуется одноразовый код двухфакторной аутентификации (TOTP)",
                    }

                # 2. Extract JWT token (accessToken in modern Bambu API, fallback to token)
                token = res_json.get("accessToken") or res_json.get("token")
                if not token or not str(token).strip():
                    err_msg = res_json.get("error") or res_json.get("message") or "Bambu Cloud не предоставил токен авторизации (accessToken)"
                    return {
                        "success": False,
                        "requires_code": False,
                        "error": str(err_msg),
                    }

                clean_token = str(token).strip()
                user = res_json.get("user") or {}
                user_id = str(user.get("id") or user.get("uid") or "")

                # If user_id missing in response body, decode it from JWT claims
                if not user_id:
                    jwt_claims = cls.decode_jwt_claims(clean_token)
                    user_id = str(jwt_claims.get("sub") or jwt_claims.get("uid") or jwt_claims.get("userId") or "")
                    if not user.get("name") and jwt_claims.get("name"):
                        user["name"] = jwt_claims.get("name")

                return {
                    "success": True,
                    "token": clean_token,
                    "user_id": user_id,
                    "username": user.get("name") or account,
                    "email": user.get("email") or account,
                    "avatar": user.get("avatar"),
                }

            # Handle errors and explicit verification challenges
            err_code = res_json.get("code")
            err_msg = res_json.get("error") or res_json.get("message") or f"HTTP {resp.status_code}"

            if err_code == 1 and code:
                cls.request_email_verification_code(account, region=region)
                return {
                    "success": False,
                    "requires_code": True,
                    "code_type": "email",
                    "error": "Срок действия кода подтверждения истек. Новый код отправлен на ваш email.",
                }
            elif err_code == 2 and code:
                return {
                    "success": False,
                    "requires_code": True,
                    "code_type": "email",
                    "error": "Неверный код подтверждения. Пожалуйста, проверьте код из email.",
                }
            elif err_code in (40101, 40102) or "verification" in str(err_msg).lower():
                if not code:
                    cls.request_email_verification_code(account, region=region)
                return {
                    "success": False,
                    "requires_code": True,
                    "code_type": "email",
                    "error": "Требуется проверочный код из эл. почты",
                }

            return {
                "success": False,
                "requires_code": False,
                "error": str(err_msg) if err_msg else "Ошибка авторизации Bambu Cloud",
            }

        except httpx.TimeoutException:
            return {"success": False, "error": "Таймаут подключения к Bambu Cloud API (api.bambulab.com)"}
        except httpx.RequestError as exc:
            return {"success": False, "error": f"Ошибка сети при обращении к Bambu Cloud: {str(exc)}"}
        except Exception as exc:
            return {"success": False, "error": f"Непредвиденная ошибка: {str(exc)}"}

    @classmethod
    def get_profile(
        cls,
        token: str,
        region: str = "global",
        timeout: float = 10.0,
    ) -> Dict[str, Any]:
        """Retrieves user profile and account ID from an active auth token."""
        if not token or not isinstance(token, str) or not token.strip():
            return {"success": False, "error": "Токен авторизации пуст или отсутствует"}

        base_url = cls.get_base_url(region)
        endpoint = f"{base_url}/v1/user-service/my/profile"
        headers = {**DEFAULT_HEADERS, "Authorization": f"Bearer {token.strip()}"}

        try:
            with httpx.Client(timeout=timeout) as client:
                resp = client.get(endpoint, headers=headers)

            if resp.status_code == 200:
                data = resp.json()
                user_id = str(data.get("id") or data.get("uid") or "")
                return {
                    "success": True,
                    "user_id": user_id,
                    "username": data.get("name"),
                    "email": data.get("email"),
                }
            elif resp.status_code == 401:
                return {"success": False, "error": "Токен авторизации недействителен или истек (401)"}
            return {"success": False, "error": f"Ошибка профиля Bambu Cloud: HTTP {resp.status_code}"}
        except Exception as exc:
            return {"success": False, "error": str(exc)}

    @classmethod
    def get_bind_devices(
        cls,
        token: str,
        region: str = "global",
        timeout: float = 12.0,
    ) -> Dict[str, Any]:
        """Retrieves list of 3D printers bound to the authenticated user account."""
        if not token or not isinstance(token, str) or not token.strip():
            return {"success": False, "error": "Токен авторизации пуст или отсутствует"}

        base_url = cls.get_base_url(region)
        endpoint = f"{base_url}/v1/iot-service/api/user/bind"
        headers = {**DEFAULT_HEADERS, "Authorization": f"Bearer {token.strip()}"}

        try:
            with httpx.Client(timeout=timeout) as client:
                resp = client.get(endpoint, headers=headers)

            if resp.status_code == 200:
                data = resp.json()
                raw_devices = data.get("devices") or []
                clean_devices = []
                for dev in raw_devices:
                    dev_id = dev.get("dev_id") or dev.get("serial") or ""
                    clean_devices.append({
                        "serial_number": dev_id.strip().upper(),
                        "name": dev.get("name") or dev.get("dev_model_name") or "Bambu 3D Printer",
                        "model": dev.get("dev_model_name") or dev.get("dev_product_name") or "P1S",
                        "product_name": dev.get("dev_product_name"),
                        "online": bool(dev.get("online")),
                        "print_status": dev.get("print_status", "IDLE"),
                        "access_code": dev.get("dev_access_code"),
                        "nozzle_diameter": dev.get("nozzle_diameter", 0.4),
                    })
                return {"success": True, "devices": clean_devices}
            elif resp.status_code == 401:
                return {"success": False, "error": "Сессия истекла (401). Выполните повторный вход."}
            return {"success": False, "error": f"Ошибка получения списка устройств: HTTP {resp.status_code}"}
        except Exception as exc:
            return {"success": False, "error": f"Ошибка сети при запросе устройств: {str(exc)}"}

    @staticmethod
    def detect_local_bambu_studio_conf() -> Dict[str, Any]:
        """Detects serial numbers, access codes, and account IDs saved by local Bambu Studio."""
        appdata = os.getenv("APPDATA")
        if not appdata:
            return {"found": False}

        conf_file = Path(appdata) / "BambuStudio" / "BambuStudio.conf"
        user_dir = Path(appdata) / "BambuStudio" / "user"

        account_ids = []
        if user_dir.exists():
            for item in user_dir.iterdir():
                if item.is_dir() and item.name.isdigit():
                    account_ids.append(item.name)

        if not conf_file.exists():
            return {"found": len(account_ids) > 0, "account_ids": account_ids}

        try:
            raw_text = conf_file.read_text(encoding="utf-8", errors="ignore")
            decoder = json.JSONDecoder()
            data, _ = decoder.raw_decode(raw_text)

            access_codes = data.get("access_code", {})
            printers = []
            for serial, code in access_codes.items():
                printers.append({
                    "serial_number": serial.strip().upper(),
                    "access_code": str(code).strip(),
                })

            return {
                "found": True,
                "conf_path": str(conf_file),
                "account_ids": account_ids,
                "printers": printers,
            }
        except Exception as exc:
            logger.debug(f"Error parsing local BambuStudio.conf: {exc}")
            return {"found": False, "error": str(exc)}


class BambuCloudLiveClient:
    """Persistent background client for Bambu Cloud MQTT broker (TLS port 8883)."""

    def __init__(
        self,
        printer_id: int,
        serial_number: str,
        account_id: str,
        auth_token: str,
        region: str = "global",
        on_telemetry_update: Optional[Callable[[int, Dict[str, Any]], None]] = None,
    ):
        self.printer_id = printer_id
        self.serial_number = serial_number.strip().upper()
        self.account_id = account_id.strip()
        self.auth_token = auth_token.strip()
        self.region = region.lower()
        self.broker_host = BambuCloudAuth.get_mqtt_host(self.region)
        self.port = 8883
        self.on_telemetry_update = on_telemetry_update

        self._stop_event = threading.Event()
        self._connected_event = threading.Event()
        self._telemetry_event = threading.Event()
        self._thread: Optional[threading.Thread] = None
        self._client: Optional[Any] = None
        self._is_connected = False
        self._auth_failed = False
        self._latest_telemetry: Dict[str, Any] = {}
        self._latest_info: Dict[str, Any] = {}
        self._lock = threading.Lock()

        # Safe diagnostic tracking (NO tokens / passwords recorded)
        self._last_connack: Optional[Dict[str, Any]] = None
        self._last_suback: Optional[Dict[str, Any]] = None
        self._last_message_time: Optional[str] = None
        self._messages_count: int = 0
        self._last_payload_fields: List[str] = []
        self._last_parsed_summary: Dict[str, Any] = {}

    @property
    def is_connected(self) -> bool:
        return self._is_connected

    @property
    def is_auth_failed(self) -> bool:
        return self._auth_failed

    @property
    def has_telemetry(self) -> bool:
        with self._lock:
            return bool(self._latest_telemetry and ("nozzle_temper" in self._latest_telemetry or "gcode_state" in self._latest_telemetry))

    def get_latest_telemetry(self) -> Dict[str, Any]:
        with self._lock:
            return dict(self._latest_telemetry)

    def get_latest_info(self) -> Dict[str, Any]:
        """Last `get_version` reply (module firmware / hardware versions)."""
        with self._lock:
            return dict(self._latest_info)

    def wait_for_telemetry(self, timeout: float = 2.0) -> bool:
        """Blocks until first live telemetry packet arrives, or timeout expires."""
        return self._telemetry_event.wait(timeout=timeout)

    def get_diagnostics(self) -> Dict[str, Any]:
        """Returns safe connection & protocol diagnostics without leaking credentials."""
        with self._lock:
            return {
                "mqtt_connected": self._is_connected,
                "broker": f"{self.broker_host}:{self.port}",
                "report_topic": f"device/{self.serial_number}/report",
                "request_topic": f"device/{self.serial_number}/request",
                "last_connack": self._last_connack,
                "last_suback": self._last_suback,
                "last_message_time": self._last_message_time,
                "messages_count": self._messages_count,
                "last_payload_fields": list(self._last_payload_fields[:25]),
                "last_parsed_summary": dict(self._last_parsed_summary),
            }

    def request_pushall(self):
        """Sends a pushall command to request current printer and AMS status."""
        if self._client and self._is_connected:
            try:
                self._client.publish(
                    f"device/{self.serial_number}/request",
                    json.dumps({"pushing": {"sequence_id": "1", "command": "pushall"}}),
                )
            except Exception as exc:
                logger.debug(f"Failed to publish pushall to cloud: {exc}")

    def start(self):
        if not PAHO_AVAILABLE or not self.serial_number or not self.auth_token or not self.account_id:
            return
        if self._thread and self._thread.is_alive():
            return
        self._stop_event.clear()
        self._connected_event.clear()
        self._telemetry_event.clear()
        self._auth_failed = False
        self._thread = threading.Thread(
            target=self._run_loop,
            name=f"BambuCloudClient-{self.printer_id}",
            daemon=True,
        )
        self._thread.start()

    def stop(self):
        self._stop_event.set()
        self._connected_event.set()
        self._telemetry_event.set()
        if self._client:
            try:
                self._client.loop_stop()
                self._client.disconnect()
            except Exception:
                pass
        self._is_connected = False
        if self._thread and self._thread.is_alive():
            self._thread.join(timeout=2.0)

    def _run_loop(self):
        backoff = 5.0
        max_backoff = 60.0

        while not self._stop_event.is_set() and not self._auth_failed:
            try:
                self._connected_event.clear()
                # Use standard system CA for public DigiCert Bambu Cloud SSL
                ssl_ctx = ssl.create_default_context()

                client_id = f"pp_cloud_{self.account_id}_{uuid.uuid4().hex[:6]}"
                if hasattr(mqtt, "CallbackAPIVersion"):
                    client = mqtt.Client(
                        mqtt.CallbackAPIVersion.VERSION2,
                        client_id=client_id,
                        protocol=mqtt.MQTTv311,
                    )
                else:
                    client = mqtt.Client(
                        client_id=client_id,
                        protocol=mqtt.MQTTv311,
                    )

                # In Bambu Cloud MQTT: username is u_<account_id>, password is JWT token
                mqtt_user = f"u_{self.account_id}" if not self.account_id.startswith("u_") else self.account_id
                client.username_pw_set(username=mqtt_user, password=self.auth_token)
                client.tls_set_context(ssl_ctx)

                def on_connect(c, ud, flags, rc_or_reason, *args, **kwargs):
                    rc = getattr(rc_or_reason, "value", rc_or_reason)
                    self._last_connack = {
                        "rc": rc,
                        "time": datetime.now(timezone.utc).isoformat(),
                        "status": "Granted QoS (0)" if rc == 0 else f"Rejected code {rc}",
                    }
                    if rc == 0:
                        self._is_connected = True
                        self._connected_event.set()
                        logger.info(f"Connected to Bambu Cloud MQTT for printer #{self.printer_id} ({self.serial_number})")
                        c.subscribe(f"device/{self.serial_number}/report")
                        # Request pushall
                        c.publish(
                            f"device/{self.serial_number}/request",
                            json.dumps({"pushing": {"sequence_id": "1", "command": "pushall"}}),
                        )
                        c.publish(
                            f"device/{self.serial_number}/request",
                            json.dumps({"info": {"sequence_id": "2", "command": "get_version"}}),
                        )
                    else:
                        self._is_connected = False
                        self._connected_event.clear()
                        logger.warning(f"Bambu Cloud MQTT connect rejected: code {rc}")
                        if rc in (4, 5):  # Not authorized or bad username/password
                            self._auth_failed = True

                def on_subscribe(c, ud, mid, reason_codes_or_rc, *args, **kwargs):
                    self._last_suback = {
                        "mid": mid,
                        "topic": f"device/{self.serial_number}/report",
                        "time": datetime.now(timezone.utc).isoformat(),
                        "status": "Subscribed",
                    }

                def on_disconnect(c, ud, *args, **kwargs):
                    self._is_connected = False
                    self._connected_event.clear()

                def on_message(c, ud, msg, *args, **kwargs):
                    try:
                        payload = json.loads(msg.payload.decode("utf-8", errors="ignore"))
                        info_block = payload.get("info")
                        if isinstance(info_block, dict) and "module" in info_block:
                            with self._lock:
                                self._latest_info = info_block
                        if getattr(msg, "retain", False) is True or getattr(msg, "dup", False) is True:
                            return
                        print_block = payload.get("print")
                        if isinstance(print_block, dict):
                            self._messages_count += 1
                            self._last_message_time = datetime.now(timezone.utc).isoformat()
                            self._last_payload_fields = list(print_block.keys())
                            self._telemetry_event.set()
                            self._handle_print_report(print_block)
                    except Exception as exc:
                        logger.debug(f"Bambu Cloud telemetry parse error: {exc}")

                client.on_connect = on_connect
                client.on_subscribe = on_subscribe
                client.on_disconnect = on_disconnect
                client.on_message = on_message

                self._client = client
                client.connect(self.broker_host, port=self.port, keepalive=30)
                client.loop_start()

                # Await initial connection handshake from broker
                if not self._connected_event.wait(timeout=10.0) and not self._is_connected:
                    client.loop_stop()
                    client.disconnect()
                    if not self._stop_event.is_set() and not self._auth_failed:
                        self._stop_event.wait(backoff)
                        backoff = min(backoff * 1.5, max_backoff)
                    continue

                backoff = 5.0

                while not self._stop_event.is_set() and self._is_connected and not self._auth_failed:
                    # Heartbeat pushall every 30 seconds (or immediate wakeup on stop)
                    if self._stop_event.wait(30.0):
                        break
                    if self._is_connected and not self._stop_event.is_set():
                        try:
                            client.publish(
                                f"device/{self.serial_number}/request",
                                json.dumps({"pushing": {"sequence_id": "1", "command": "pushall"}}),
                            )
                        except Exception:
                            break

                client.loop_stop()
                client.disconnect()

            except Exception as exc:
                self._is_connected = False
                logger.debug(f"Bambu Cloud client connection error: {exc}")

            if not self._stop_event.is_set() and not self._auth_failed:
                self._stop_event.wait(backoff)
                backoff = min(backoff * 1.5, max_backoff)

    def _handle_print_report(self, data: Dict[str, Any]):
        with self._lock:
            self._latest_telemetry.update(data)
            self._latest_telemetry["last_seen"] = datetime.now(timezone.utc).isoformat()
            self._latest_telemetry["source"] = "bambu_cloud"

            summary: Dict[str, Any] = {}
            if "nozzle_temper" in self._latest_telemetry:
                summary["nozzle_temp"] = self._latest_telemetry["nozzle_temper"]
            if "bed_temper" in self._latest_telemetry:
                summary["bed_temp"] = self._latest_telemetry["bed_temper"]
            if "gcode_state" in self._latest_telemetry:
                summary["gcode_state"] = self._latest_telemetry["gcode_state"]
            if "mc_percent" in self._latest_telemetry:
                summary["progress"] = self._latest_telemetry["mc_percent"]
            if "ams" in self._latest_telemetry:
                summary["has_ams"] = True
            self._last_parsed_summary = summary
            telemetry = {**self._latest_telemetry, "_fresh_fields": tuple(data)}

        if self.on_telemetry_update:
            try:
                self.on_telemetry_update(self.printer_id, telemetry)
            except Exception as exc:
                logger.error(f"Error in cloud telemetry callback: {exc}")
