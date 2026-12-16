"""EcoFlow cloud client: the account's own stations and the ones shared with it.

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

import protobuf_v3

log = logging.getLogger("ecoflow")

UA = "EcoFlow/5.1.0 (Android; 10)"
ONLINE_TIMEOUT = 90          # seconds without data -> offline
QUOTA_INTERVAL = 30          # seconds between full latestQuotas requests while data flows
WAKE_INTERVAL = 5            # ...and while the station is silent
QUIET_AFTER = 15             # seconds without data that count as "silent"
LIST_INTERVAL = 120          # seconds between refreshes of the account's device list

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


class Device:
    """One station: last known values and how to reach it."""

    def __init__(self, sn, name="", shared=False, data=None, t=0.0):
        self.sn = sn
        self.name = name or sn
        self.shared = shared
        self.data = dict(data or {})
        self.last_update = float(t or 0.0)
        self.live = False            # data received in this session
        self.listed = None           # online flag from the device list
        self.soc = None              # charge from the device list, while there is no data
        self.cloud_offline = False   # the cloud says the station is not connected
        self.next_request = 0.0
        self.born = time.time()

    def status(self, conn):
        fresh = self.live and time.time() - self.last_update <= ONLINE_TIMEOUT
        if conn == "error" or (conn == "connecting" and not fresh):
            return conn
        if fresh and not self.cloud_offline:
            return "online"
        waiting = not self.live and time.time() - self.born < ONLINE_TIMEOUT
        return "connecting" if waiting and not self.cloud_offline and self.listed is not False else "offline"


class EcoFlowClient:
    def __init__(self, email, password, sn, api_host="api.ecoflow.com", cached=None):
        """cached: {sn: {"name", "shared", "data", "t"}} from the previous run."""
        self.email = email
        self.password = password
        self.sn = sn.strip()
        self.api_host = api_host or "api.ecoflow.com"
        self.http_host = self.api_host

        self.lock = threading.Lock()
        self.devices = {sn: Device(sn, c.get("name"), c.get("shared", False), c.get("data"), c.get("t"))
                        for sn, c in (cached or {}).items()}
        self.devices.setdefault(self.sn, Device(self.sn))
        self.status = "connecting"      # account connection: connecting | online | error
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

    def snapshot(self, sn=None):
        with self.lock:
            dev = self.devices.get(sn or self.sn) or self.devices[self.sn]
            data = dict(dev.data)
        age = time.time() - dev.last_update if dev.last_update else None
        return {"sn": dev.sn, "name": dev.name, "shared": dev.shared, "data": data, "age": age,
                "status": dev.status(self.status), "error": self.error}

    def device_list(self):
        """Own station first, then the rest of the account, then shared ones."""
        with self.lock:
            devs = list(self.devices.values())
        return sorted(devs, key=lambda d: (d.sn != self.sn, d.shared, d.name))

    # ---------- main loop ----------
    def _run(self):
        backoff = 5
        while not self._stop.is_set():
            try:
                self._authorize()
                self._refresh_devices()
                self._connect_mqtt()
                backoff = 5
                last_auth = last_list = time.time()
                while not self._stop.is_set():
                    now = time.time()
                    for dev in self.device_list():
                        if now >= dev.next_request:
                            self._request_quotas(dev)
                            quiet = now - dev.last_update > QUIET_AFTER
                            asleep = dev.cloud_offline or dev.listed is False
                            dev.next_request = now + (WAKE_INTERVAL if quiet and not asleep else QUOTA_INTERVAL)
                    if now - last_list > LIST_INTERVAL:
                        last_list = now
                        self._refresh_devices()
                    # credentials expire: re-login every 6 hours or after long silence
                    silent = now - max(last_auth, *(d.last_update for d in self.device_list())) > 300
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

    def _refresh_devices(self):
        """Own ("bound") and shared stations of the account. Failure keeps the previous list."""
        try:
            r = requests.get(f"https://{self.http_host}/iot-service/user/device", params={"userId": self.user_id},
                             headers={"lang": "en_US", "authorization": f"Bearer {self.token}", "User-Agent": UA},
                             timeout=15)
            found = _json(r)["data"]
            listed = {}
            for group in ("bound", "share"):
                for sn, info in (found.get(group) or {}).items():
                    listed.setdefault(sn, (group == "share", info or {}))
        except Exception as e:  # noqa: BLE001
            log.warning("device list: %s", e)
            return
        new = []
        with self.lock:
            for sn, (shared, info) in listed.items():
                if sn not in self.devices:
                    self.devices[sn] = Device(sn)
                    new.append(sn)
                dev = self.devices[sn]
                dev.name, dev.shared = info.get("deviceName") or dev.name, shared
                dev.listed = bool(info.get("online")) if info.get("online") is not None else None
                dev.soc = info.get("soc")
            for sn in [sn for sn in self.devices if sn not in listed and sn != self.sn]:
                del self.devices[sn]                  # access was withdrawn
        for sn in new:
            self._subscribe(sn)
        log.info("Devices: %d", len(self.devices))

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
            self.status = "online"
            self.error = ""
            for dev in self.device_list():
                self._subscribe(dev.sn)
                dev.next_request = 0.0
        else:
            self.status = "error"
            self.error = f"MQTT: {reason_code}"

    def _subscribe(self, sn):
        if self.client and self.client.is_connected():
            for topic in (f"/app/device/property/{sn}", f"/app/{self.user_id}/{sn}/thing/property/get_reply",
                          f"/app/{self.user_id}/{sn}/thing/property/set_reply"):
                self.client.subscribe(topic)

    def _request_quotas(self, dev):
        if not self.client or not self.client.is_connected():
            return
        payload = {"from": "Android", "id": f"{int(time.time() * 1000)}{random.randint(100, 999)}",
                   "moduleType": 0, "operateType": "latestQuotas", "params": {}, "version": "1.1"}
        topic = f"/app/{self.user_id}/{dev.sn}/thing/property/get"
        is_v3 = any(k.startswith("v3.") for k in dev.data)
        try:
            # get -> get_reply returns the full quota set. DELTA 2 understands JSON, DELTA 3 only
            # protobuf; until the station has answered once, stations other than R... get both.
            if not is_v3:
                self.client.publish(topic, json.dumps(payload))
            if is_v3 or not (dev.data or dev.sn.startswith("R")):
                self.client.publish(topic, protobuf_v3.get_all_request())
        except Exception:
            pass

    def _on_message(self, client, userdata, message):
        dev = next((d for d in self.device_list() if d.sn in message.topic), None)
        if not dev:
            return
        try:
            msg = json.loads(message.payload.decode("utf-8"))
        except ValueError:
            msg = None
        try:
            self._store(dev, _flat_json(msg) if msg is not None else protobuf_v3.decode(message.payload))
        except protobuf_v3.Offline:
            dev.cloud_offline = True
        except Exception:
            log.debug("unreadable message from %s", dev.sn[:4])

    def _store(self, dev, flat):
        if not flat:
            return
        with self.lock:
            dev.data.update(flat)
        dev.last_update = time.time()
        dev.live, dev.cloud_offline = True, False


# ---------- parsing ----------
def _flat_json(msg):
    if not isinstance(msg, dict):
        return {}
    params = msg.get("params") or msg.get("data") or msg
    if isinstance(params, dict) and isinstance(params.get("quotaMap"), dict):
        params = params["quotaMap"]
    if not isinstance(params, dict):
        return {}
    prefix = TYPECODE_PREFIX.get(msg.get("typeCode")) or MODULE_PREFIX.get(msg.get("moduleType"))
    flat = {}
    _flatten(params, "", flat)
    if prefix and flat and not any("." in k for k in flat):
        flat = {f"{prefix}.{k}": v for k, v in flat.items()}
    return flat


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
