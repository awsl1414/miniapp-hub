#!/usr/bin/env python3
"""确认 /download 的 size 语义与 /upload 回执，只读少量字节。"""
import json, os, ssl, time, http.client

HOST = "node-103-27-27-20.speedtest.cn"; IP = "103.27.27.20"; PORT = 51090
UA = "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/537.36 Chrome/158.0.0.0 Safari/537.36"

def ctx():
    c = ssl.create_default_context(); c.check_hostname = False; c.verify_mode = ssl.CERT_NONE; return c

def req(method, path, body=None, limit=64, timeout=10.0, headers=None):
    conn = http.client.HTTPSConnection(IP, PORT, timeout=timeout, context=ctx())
    conn.host = HOST
    h = {"Host": HOST, "User-Agent": UA, "Origin": "https://www.speedtest.cn"}
    if headers: h.update(headers)
    t0 = time.perf_counter()
    try:
        conn.request(method, path, body=body, headers=h)
        r = conn.getresponse()
        data = r.read(limit)
        hs = {k.lower(): v for k, v in r.getheaders()}
        return {"status": r.status, "ms": round((time.perf_counter()-t0)*1000,1),
                "content_length": hs.get("content-length"), "content_type": hs.get("content-type"),
                "content_disposition": hs.get("content-disposition"),
                "body_len_read": len(data), "body_head_hex": data[:32].hex()}
    except Exception as e:
        return {"error": f"{type(e).__name__}: {e}"}
    finally:
        conn.close()

out = {}
for size in (1, 1024, 8192, 65536, 1048576, 10485760, 20971520, 104857600, -1, "abc"):
    out[f"download_size_{size}"] = req("GET", f"/download?size={size}&r=0.1")
out["download_head"] = req("HEAD", "/download?size=65536")
out["download_path_slash"] = req("GET", "/download/?size=65536")
for n in (1, 1024, 1048576):
    out[f"upload_{n}"] = req("POST", "/upload?r=0.2", body=os.urandom(n),
                             headers={"Content-Type": "application/octet-stream"}, limit=64)
out["upload_no_ct"] = req("POST", "/upload?r=0.3", body=b"abc", limit=64)
out["upload_chunked_like"] = req("POST", "/upload?r=0.4", body=b"x"*3000,
                                 headers={"Content-Type": "application/octet-stream"}, limit=64)
print(json.dumps(out, ensure_ascii=False, indent=2))
