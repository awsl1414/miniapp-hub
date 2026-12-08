#!/usr/bin/env python3
"""nodes-api.speedtest.cn 参数面与 UA/Referer 变体只读探测。

低强度：每组参数 1 次请求，全部组不超过 30 次；只读 GET，不写入、不压测。
输出 JSON 到 stdout，记录每组的条数、https/ver/主机形态与 meta.ip。
依赖：Python 3.9+ 与 openssl CLI。
"""
import http.client
import json
import shutil
import subprocess
import urllib.parse

API_HOST = "nodes-api.speedtest.cn"
KEY_HEX = b"5ECC5D62140EC099".hex()
IV_HEX = b"E63EA892A702EEAA".hex()
CHROME_UA = (
    "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/537.36 "
    "(KHTML, like Gecko) Chrome/158.0.0.0 Safari/537.36"
)
# 微信内置浏览器与小程序请求的 UA 形态不同；这里只观察接口是否按 UA 分支。
WECHAT_UA = (
    "Mozilla/5.0 (iPhone; CPU iPhone OS 18_1 like Mac OS X) AppleWebKit/605.1.15 "
    "(KHTML, like Gecko) Mobile/15E148 MicroMessenger/8.0.55(0x18003728) "
    "NetType/WIFI Language/zh_CN"
)


def crypt(data: bytes, decrypt: bool) -> bytes:
    openssl = shutil.which("openssl")
    if not openssl:
        raise RuntimeError("需要 openssl CLI")
    args = [openssl, "enc", "-aes-128-cbc", "-K", KEY_HEX, "-iv", IV_HEX, "-base64", "-A"]
    if decrypt:
        args.insert(2, "-d")
    out = subprocess.run(args, input=data, capture_output=True, check=True)
    return out.stdout.strip()


def query(params: dict | None, ua: str, referer: str, timeout: float = 15.0) -> dict:
    headers = {
        "User-Agent": ua,
        "Referer": referer,
        "Accept": "application/json, text/plain, */*",
    }
    path = "/"
    if params is not None:
        headers["ENCRYPT"] = "true"
        cipher = crypt(json.dumps(params, separators=(",", ":")).encode(), decrypt=False)
        path = "/?" + urllib.parse.urlencode({"data": cipher.decode()})
    conn = http.client.HTTPSConnection(API_HOST, timeout=timeout)
    try:
        conn.request("GET", path, headers=headers)
        resp = conn.getresponse()
        raw = resp.read(65536)
        status = resp.status
    finally:
        conn.close()
    body = json.loads(raw.decode())
    plain = json.loads(crypt(body["data"].encode(), decrypt=True))
    nodes = plain.get("data") or []
    return {
        "status": status,
        "count": len(nodes),
        "meta": plain.get("meta") or {},
        "https_flags": sorted({str(n.get("https")) for n in nodes}),
        "versions": sorted({str(n.get("ver")) for n in nodes}),
        "host_kinds": sorted({_kind(n.get("host", "")) for n in nodes}),
        "ids": sorted({str(n.get("id")) for n in nodes}),
        "sample": [
            {k: n.get(k) for k in ("id", "host", "https", "ver", "pingUrl", "websocketUrl")}
            for n in nodes[:3]
        ],
    }


def _kind(host: str) -> str:
    if not host:
        return "empty"
    head = host.rsplit(":", 1)[0]
    return "ip" if head.replace(".", "").isdigit() else "dns"


BASE = {"type": "multi", "https": 1, "browser": 1, "domainType": 2, "use_cdn": 1, "short_sign": 1}

CASES = [
    ("default_no_params", None, CHROME_UA, "https://www.speedtest.cn/"),
    ("web_base", dict(BASE), CHROME_UA, "https://www.speedtest.cn/"),
    ("web_base_page1_limitnode", dict(BASE, page=1, limitNodePage=1), CHROME_UA, "https://www.speedtest.cn/"),
    ("https0", dict(BASE, https=0), CHROME_UA, "https://www.speedtest.cn/"),
    ("domainType0", dict(BASE, domainType=0), CHROME_UA, "https://www.speedtest.cn/"),
    ("domainType1", dict(BASE, domainType=1), CHROME_UA, "https://www.speedtest.cn/"),
    ("use_cdn0", dict(BASE, use_cdn=0), CHROME_UA, "https://www.speedtest.cn/"),
    ("browser0", dict(BASE, browser=0), CHROME_UA, "https://www.speedtest.cn/"),
    ("wechat_ua", dict(BASE), WECHAT_UA, "https://www.speedtest.cn/"),
    ("wechat_ua_no_referer", dict(BASE), WECHAT_UA, ""),
    ("no_referer", dict(BASE), CHROME_UA, ""),
    ("m_referer", dict(BASE), CHROME_UA, "https://m.speedtest.cn/"),
    ("app_api_referer", dict(BASE), CHROME_UA, "https://app-api.speedtest.cn/"),
    ("type_single", dict(BASE, type="single"), CHROME_UA, "https://www.speedtest.cn/"),
]

out = {}
for name, params, ua, ref in CASES:
    try:
        out[name] = query(params, ua, ref)
    except Exception as exc:  # 只记录失败，不重试放大请求量
        out[name] = {"error": f"{type(exc).__name__}: {exc}"}
print(json.dumps(out, ensure_ascii=False, indent=1))
