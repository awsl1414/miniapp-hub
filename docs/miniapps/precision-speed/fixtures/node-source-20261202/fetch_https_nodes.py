#!/usr/bin/env python3
"""取 nodes-api 在网页前端参数下返回的完整节点记录，输出 JSON 到 stdout。

参数与前端 chunk31/chunk165 一致，只发一次请求。
"""
import http.client
import json
import shutil
import subprocess
import urllib.parse

HOST = "nodes-api.speedtest.cn"
KEY_HEX = b"5ECC5D62140EC099".hex()
IV_HEX = b"E63EA892A702EEAA".hex()
PARAMS = {"type": "multi", "https": 1, "browser": 1, "domainType": 2,
          "use_cdn": 1, "short_sign": 1, "page": 1, "limitNodePage": 1}
UA = ("Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/537.36 "
      "Chrome/158.0.0.0 Safari/537.36")


def aes(data: bytes, decrypt: bool) -> bytes:
    args = [shutil.which("openssl"), "enc", "-aes-128-cbc", "-K", KEY_HEX,
            "-iv", IV_HEX, "-base64", "-A"]
    if decrypt:
        args.insert(2, "-d")
    return subprocess.run(args, input=data, capture_output=True, check=True).stdout.strip()


cipher = aes(json.dumps(PARAMS, separators=(",", ":")).encode(), False)
conn = http.client.HTTPSConnection(HOST, timeout=15)
conn.request("GET", "/?" + urllib.parse.urlencode({"data": cipher.decode()}),
             headers={"User-Agent": UA, "Referer": "https://www.speedtest.cn/",
                      "ENCRYPT": "true", "Accept": "application/json, text/plain, */*"})
body = json.loads(conn.getresponse().read(65536))
conn.close()
print(json.dumps(json.loads(aes(body["data"].encode(), True)), ensure_ascii=False, indent=1))
