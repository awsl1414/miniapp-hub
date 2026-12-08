#!/usr/bin/env python3
"""逐一只读核对候选节点来源：其他 speedtest.cn 接口与 Ookla 公开接口。

每个端点 1 次 GET，只记录状态码、大小与前 400 字节指纹；不写入、不压测。
输出 JSON 到 stdout。
"""
import json
import urllib.error
import urllib.request

UA = ("Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/537.36 "
      "Chrome/158.0.0.0 Safari/537.36")
TARGETS = [
    ("nodes_api_bare", "https://nodes-api.speedtest.cn/"),
    ("app_api_latest", "https://app-api.speedtest.cn/appVersion/latest"),
    ("app_api_applist", "https://app-api.speedtest.cn/appVersion/appList"),
    ("api_v3_ip", "https://api-v3.speedtest.cn/ip"),
    ("api_v3_nearby", "https://api-v3.speedtest.cn/speed/nearbySpeed"),
    ("forge_v2_web_sponsor", "https://forge.speedtest.cn/api/v2/web/sponsor"),
    ("b_api_root", "https://b-api.speedtest.cn/"),
    ("b_site_root", "https://b.speedtest.cn/"),
    ("pro_api_root", "https://pro-api.speedtest.cn/"),
    ("prom_root", "https://pro-m.speedtest.cn/"),
    ("m_site", "http://m.speedtest.cn/"),
    ("ookla_js_servers", "https://www.speedtest.net/api/js/servers?engine=js&limit=2"),
    ("ookla_speedtest_root", "https://www.speedtest.net/"),
]


def fetch(name: str, url: str) -> dict:
    req = urllib.request.Request(url, headers={"User-Agent": UA,
                                               "Referer": "https://www.speedtest.cn/"})
    try:
        with urllib.request.urlopen(req, timeout=15) as resp:
            body = resp.read(4096)
            return {"status": resp.status, "ctype": resp.headers.get("content-type"),
                    "len_sample": len(body), "head": body[:400].decode("latin1")}
    except urllib.error.HTTPError as exc:
        body = exc.read(1024)
        return {"status": exc.code, "head": body[:300].decode("latin1", "replace")}
    except Exception as exc:
        return {"error": f"{type(exc).__name__}: {exc}"}


print(json.dumps({n: fetch(n, u) for n, u in TARGETS}, ensure_ascii=False, indent=1))
