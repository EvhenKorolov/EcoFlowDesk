"""EcoFlow cloud client for DELTA 2.

Same data path as ecoflow_exporter.py (the one that produced real metrics):
login to the EcoFlow app API, get MQTT credentials, subscribe to the device
topic and ask for "latestQuotas" periodically (the reply carries all values). Everything lands in one flat dict of dotted keys such as
"pd.soc", "inv.acInVol", "bms_bmsStatus.temp".
"""

import base64
import json
import logging
import random
import ssl
import threading
import time
import uuid

import paho.mqtt.client as mqtt
import requests

log = logging.getLogger("ecoflow")

UA = "EcoFlow/5.1.0 (Android; 10)"
ONLINE_TIMEOUT = 90          # seconds without data -> offline
QUOTA_INTERVAL = 30          # seconds between full latestQuotas requests while data flows
WAKE_INTERVAL = 5            # ...and while the station is silent
QUIET_AFTER = 15             # seconds without data that count as "silent"

# Why "get": the station only streams to the cloud while some app asks it to.
# A latestQuotas request on .../thing/property/get (what the phone app sends)
# returns the full set on get_reply and wakes the push stream on
# /app/device/property/<sn>. The old exporter sent it to ".../set" only, which the
# station ignores, so data appeared only while the phone app was open.

# typeCode / moduleType -> key prefix, for messages whose params have no prefix
TYPECODE_PREFIX = {
    "pdStatus": "pd", "invStatus": "inv", "mpptStatus": "mppt",
    "bmsStatus": "bms_bmsStatus", "emsStatus": "bms_emsStatus",
    "bmsInfo": "bms_bmsInfo", "kitInfo": "bms_kitInfo",
}
MODULE_PREFIX = {1: "pd", 2: "bms_bmsStatus", 3: "inv", 5: "mppt"}


class EcoFlowClient:
    def __init__(self, email, password, sn, api_host="api.ecoflow.com", cached=None, cached_at=0.0):
        self.email = email
        self.password = password
        self.sn = sn.strip()
        self.api_host = api_host or "api.ecoflow.com"
        self.http_host = self.api_host

        self.data = dict(cached or {})
        self.lock = threading.Lock()
        self.last_update = float(cached_at or 0.0)
        self.status = "connecting"      # connecting | online | offline | error
        self.error = ""

        self.token = None
        self.user_id = None
        self.client = None
        self._stop = threading.Event()
        self._thread = None

    # ---------- public ----------
    def start(self):
        self._thread = threading.Thread(target=self._run, daemon=True)
        self._thread.start()

    def stop(self):
        self._stop.set()
        try:
            if self.client:
                self.client.loop_stop()
                self.client.disconnect()
        except Exception:
            pass

    def snapshot(self):
        with self.lock:
            data = dict(self.data)
        age = time.time() - self.last_update if self.last_update else None
        status = self.status
        if status == "online" and (age is None or age > ONLINE_TIMEOUT):
            status = "offline"
        return {"data": data, "age": age, "status": status, "error": self.error}

    # ---------- main loop ----------
    def _run(self):
        backoff = 5
        while not self._stop.is_set():
            try:
                self._authorize()
                self._connect_mqtt()
                backoff = 5
                last_quota = 0.0
                last_auth = time.time()
                while not self._stop.is_set():
                    now = time.time()
                    quiet = not self.last_update or now - self.last_update > QUIET_AFTER
                    if now - last_quota >= (WAKE_INTERVAL if quiet else QUOTA_INTERVAL):
                        self._request_quotas()
                        last_quota = now
                    # credentials expire: re-login every 6 hours or after long silence
                    silent = now - max(self.last_update, last_auth) > 300
                    if now - last_auth > 6 * 3600 or silent:
                        log.info("Re-authorizing")
                        raise ConnectionResetError("refresh")
                    self._stop.wait(1)
            except ConnectionResetError:
                pass
            except Exception as e:  # noqa: BLE001
                log.exception("client error")
                self.status = "error"
                self.error = str(e)
                self._stop.wait(backoff)
                backoff = min(backoff * 2, 120)
            finally:
                try:
                    if self.client:
                        self.client.loop_stop()
                        self.client.disconnect()
                except Exception:
                    pass

    def _authorize(self):
        self.status = "connecting"
        self.error = ""
        r = requests.post(
            f"https://{self.api_host}/auth/login",
            json={"email": self.email,
                  "password": base64.b64encode(self.password.encode()).decode(),
                  "scene": "IOT_APP", "userType": "ECOFLOW"},
            headers={"lang": "en_US", "content-type": "application/json", "User-Agent": UA},
            timeout=15,
        )
        resp = _json(r)
        if str(resp.get("code")) not in ("0", "None") or "data" not in resp:
            raise RuntimeError(f"Вход не выполнен: {resp.get('message') or resp}")
        self.token = resp["data"]["token"]
        self.user_id = resp["data"]["user"]["userId"]

        r = requests.get(
            f"https://{self.api_host}/iot-auth/app/certification",
            data={"userId": self.user_id},
            headers={"lang": "en_US", "authorization": f"Bearer {self.token}"},
            timeout=15,
        )
        cert = _json(r)["data"]
        self.mqtt_url = cert["url"]
        self.mqtt_port = int(cert["port"])
        self.mqtt_user = cert["certificateAccount"]
        self.mqtt_pass = cert["certificatePassword"]
        self.http_host = "api-e.ecoflow.com" if "-e.ecoflow" in self.mqtt_url else self.api_host
        log.info("Logged in, MQTT %s:%s", self.mqtt_url, self.mqtt_port)

    def _connect_mqtt(self):
        client_id = f"ANDROID_{str(uuid.uuid4()).upper()}_{self.user_id}"
        c = mqtt.Client(mqtt.CallbackAPIVersion.VERSION2, client_id)
        c.username_pw_set(self.mqtt_user, self.mqtt_pass)
        c.tls_set(cert_reqs=ssl.CERT_REQUIRED)
        c.on_connect = self._on_connect
        c.on_message = self._on_message
        c.on_disconnect = lambda *a, **k: log.info("MQTT disconnected")
        c.reconnect_delay_set(1, 60)
        c.connect(self.mqtt_url, self.mqtt_port, keepalive=60)
        c.loop_start()
        self.client = c

    def _on_connect(self, client, userdata, flags, reason_code, properties=None):
        if reason_code == 0 or str(reason_code) == "Success":
            log.info("MQTT connected")
            client.subscribe(f"/app/device/property/{self.sn}")
            client.subscribe(f"/app/{self.user_id}/{self.sn}/thing/property/get_reply")
            client.subscribe(f"/app/{self.user_id}/{self.sn}/thing/property/set_reply")
            self._request_quotas()
        else:
            self.status = "error"
            self.error = f"MQTT: {reason_code}"

    def _request_quotas(self):
        if not self.client or not self.client.is_connected():
            return
        payload = {"from": "Android", "id": f"{int(time.time() * 1000)}{random.randint(100, 999)}",
                   "moduleType": 0, "operateType": "latestQuotas", "params": {}, "version": "1.1"}
        try:
            # get -> get_reply returns the full quota set (all ~250 values)
            self.client.publish(f"/app/{self.user_id}/{self.sn}/thing/property/get", json.dumps(payload))
        except Exception:
            pass

    def _on_message(self, client, userdata, message):
        try:
            self._ingest(json.loads(message.payload.decode("utf-8")))
        except Exception:
            pass

    # ---------- parsing ----------
    def _ingest(self, msg):
        if not isinstance(msg, dict):
            return
        params = msg.get("params") or msg.get("data") or msg
        if isinstance(params, dict) and isinstance(params.get("quotaMap"), dict):
            params = params["quotaMap"]
        if not isinstance(params, dict):
            return
        prefix = TYPECODE_PREFIX.get(msg.get("typeCode")) or MODULE_PREFIX.get(msg.get("moduleType"))
        flat = {}
        _flatten(params, "", flat)
        if not flat:
            return
        if prefix and not any("." in k for k in flat):
            flat = {f"{prefix}.{k}": v for k, v in flat.items()}
        with self.lock:
            self.data.update(flat)
        self.last_update = time.time()
        self.status = "online"
        self.error = ""


def _flatten(obj, prefix, out, depth=0):
    for k, v in obj.items():
        key = f"{prefix}{k}"
        if isinstance(v, bool):
            out[key] = int(v)
        elif isinstance(v, (int, float)):
            out[key] = v
        elif isinstance(v, dict) and depth < 2:
            _flatten(v, key + ".", out, depth + 1)


def _json(r):
    if r.status_code != 200:
        raise RuntimeError(f"HTTP {r.status_code}: {r.text[:200]}")
    return r.json()
