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
for k in ["access_code", "ams_filament_ids", "devices", "user", "recent_projects", "printers"]:
    if k in data:
        print(f"Key '{k}':", data[k])

app_data = data.get("app", {})
cloud_keys = {k: v for k, v in app_data.items() if any(x in k.lower() for x in ["user", "token", "cloud", "account", "login", "region", "dev", "email"])}
for k, v in cloud_keys.items():
    # Mask values
    val_str = str(v)
    masked = val_str[:4] + "..." + val_str[-4:] if len(val_str) > 10 else "***"
    print(f"  app.{k} = {masked}")
