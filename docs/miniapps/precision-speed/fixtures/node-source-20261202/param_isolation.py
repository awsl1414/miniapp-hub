#!/usr/bin/env python3
"""定位哪个参数让 nodes-api 从明文池切到 HTTPS+域名池。

每组只发 1 次请求，共 10 组。输出 JSON 到 stdout。
"""
import http.client
import json
import shutil
import subprocess
import urllib.parse

HOST = "nodes-api.speedtest.cn"
KEY_HEX = b"5ECC5D62140EC099".hex()
IV_HEX = b"E63EA892A702EEAA".hex()
UA = ("Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/537.36 "
      "Chrome/158.0.0.0 Safari/537.36")
FULL = {"type": "multi", "https": 1, "browser": 1, "domainType": 2,
        "use_cdn": 1, "short_sign": 1}


def aes(data: bytes, decrypt: bool) -> bytes:
    args = [shutil.which("openssl"), "enc", "-aes-128-cbc", "-K", KEY_HEX,
            "-iv", IV_HEX, "-base64", "-A"]
    if decrypt:
        args.insert(2, "-d")
    return subprocess.run(args, input=data, capture_output=True, check=True).stdout.strip()


def run(params: dict) -> dict:
    cipher = aes(json.dumps(params, separators=(",", ":")).encode(), False)
    conn = http.client.HTTPSConnection(HOST, timeout=15)
    conn.request("GET", "/?" + urllib.parse.urlencode({"data": cipher.decode()}),
                 headers={"User-Agent": UA, "Referer": "https://www.speedtest.cn/",
                          "ENCRYPT": "true", "Accept": "application/json, text/plain, */*"})
    body = json.loads(conn.getresponse().read(65536))
    conn.close()
    plain = json.loads(aes(body["data"].encode(), True))
    nodes = plain.get("data") or []
    kinds = {"ip" if n["host"].rsplit(":", 1)[0].replace(".", "").isdigit() else "dns"
             for n in nodes}
    return {"count": len(nodes), "https": sorted({str(n.get("https")) for n in nodes}),
            "host_kinds": sorted(kinds), "ids": sorted(n["id"] for n in nodes)}


CASES = {
    "full": FULL,
    "full_minus_domainType": {k: v for k, v in FULL.items() if k != "domainType"},
    "full_minus_type": {k: v for k, v in FULL.items() if k != "type"},
    "full_minus_use_cdn": {k: v for k, v in FULL.items() if k != "use_cdn"},
    "full_minus_short_sign": {k: v for k, v in FULL.items() if k != "short_sign"},
    "full_minus_browser": {k: v for k, v in FULL.items() if k != "browser"},
    "full_minus_https": {k: v for k, v in FULL.items() if k != "https"},
    "only_domainType": {"domainType": 2},
    "only_https": {"https": 1},
    "only_type": {"type": "multi"},
    "empty": {},
}
print(json.dumps({k: run(v) for k, v in CASES.items()}, ensure_ascii=False, indent=1))
