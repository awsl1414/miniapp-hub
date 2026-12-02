#!/usr/bin/env python3
"""domainType=2 下的参数组合核对：条数、https 标记与主机形态。

每组 1 次请求，共 9 组。输出 JSON 到 stdout。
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
            "host_kinds": sorted(kinds), "ids": sorted(n["id"] for n in nodes),
            "ver": sorted({str(n.get("ver")) for n in nodes})}


D = {"domainType": 2}
CASES = {
    "domainType2": D,
    "domainType2_https1": dict(D, https=1),
    "domainType2_https0": dict(D, https=0),
    "domainType2_limitNodePage1": dict(D, limitNodePage=1),
    "domainType2_https1_limitNodePage1": dict(D, https=1, limitNodePage=1),
    "domainType2_page2": dict(D, page=2),
    "domainType2_page1": dict(D, page=1),
    "domainType0_https1": {"domainType": 0, "https": 1},
    "domainType1_https1": {"domainType": 1, "https": 1},
}
print(json.dumps({k: run(v) for k, v in CASES.items()}, ensure_ascii=False, indent=1))
