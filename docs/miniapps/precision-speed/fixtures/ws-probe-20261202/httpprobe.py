#!/usr/bin/env python3
"""低强度 HTTP 探测 /download 与 /upload 的真实字节语义。"""
import json, os, ssl, socket, time, http.client

HOST = "node-103-27-27-20.speedtest.cn"
IP = "103.27.27.20"
PORT = 51090
UA = "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/537.36 Chrome/158.0.0.0 Safari/537.36"

def ctx():
    c = ssl.create_default_context(); c.check_hostname = False; c.verify_mode = ssl.CERT_NONE; return c

def req(method, path, body=None, limit=70000, timeout=10.0, headers=None):
    conn = http.client.HTTPSConnection(IP, PORT, timeout=timeout, context=ctx())
    conn.host = HOST
    h = {"Host": HOST, "User-Agent": UA, "Origin": "https://www.speedtest.cn"}
    if headers: h.update(headers)
    t0 = time.perf_counter()
    try:
        conn.request(method, path, body=body, headers=h)
        r = conn.getresponse()
        data = r.read(limit)
        return {"status": r.status, "reason": r.reason, "ms": round((time.perf_counter()-t0)*1000, 1),
                "headers": {k.lower(): v for k, v in r.getheaders()},
                "body_len": len(data), "body_head_hex": data[:48].hex(),
                "body_head_text": data[:48].decode("latin1")}
    except Exception as e:
        return {"error": f"{type(e).__name__}: {e}"}
    finally:
        conn.close()

out = {}
out["download_plain"] = req("GET", "/download", limit=64)
out["download_size64k"] = req("GET", "/download?size=65536&r=0.123456", limit=70000)
out["download_size0"] = req("GET", "/download?size=0&r=0.9", limit=64)
out["download_size8k"] = req("GET", "/download?size=8192&r=0.42", limit=9000)
out["upload_16k"] = req("POST", "/upload?r=0.777", body=os.urandom(16384),
                        headers={"Content-Type": "application/octet-stream"}, limit=1024)
out["upload_64k"] = req("POST", "/upload?r=0.888", body=os.urandom(65536),
                        headers={"Content-Type": "application/octet-stream"}, limit=1024)
out["upload_empty"] = req("POST", "/upload?r=0.999", body=b"",
                          headers={"Content-Type": "application/octet-stream"}, limit=1024)
out["hello"] = req("GET", "/hello", limit=64)
out["root_ws_get"] = req("GET", "/ws", limit=64)
print(json.dumps(out, ensure_ascii=False, indent=2))
