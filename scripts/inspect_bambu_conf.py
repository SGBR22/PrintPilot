import os
import json
import re

conf_path = os.path.expandvars(r"%APPDATA%\BambuStudio\BambuStudio.conf")
if not os.path.exists(conf_path):
    print("BambuStudio.conf not found")
    exit(0)

with open(conf_path, "r", encoding="utf-8", errors="ignore") as f:
    raw = f.read()

# BambuStudio.conf sometimes has trailing data after the main JSON object
# Let's find the main JSON block
decoder = json.JSONDecoder()
try:
    data, idx = decoder.raw_decode(raw)
    print("Parsed JSON successfully up to char", idx)
except Exception as e:
    print("Failed to decode JSON:", e)
    data = {}

print("Top level keys:", list(data.keys()))

def summarize(value):
    if isinstance(value, dict):
        return f"<object; {len(value)} entries; values redacted>"
    if isinstance(value, list):
        return f"<list; {len(value)} items; values redacted>"
    return "<value present; redacted>"


for k in ["access_code", "ams_filament_ids", "devices", "user", "recent_projects", "printers"]:
    if k in data:
        print(f"Key '{k}':", summarize(data[k]))

app_data = data.get("app", {})
cloud_keys = {k: v for k, v in app_data.items() if any(x in k.lower() for x in ["user", "token", "cloud", "account", "login", "region", "dev", "email"])}
if cloud_keys:
    print(f"Cloud-related app settings: {len(cloud_keys)} present; names and values redacted")
