#!/usr/bin/env python3
"""对社区表 speedtest.cn-CN-ID 的 HTTPS 节点做只读 TLS + /hello 核对。

从 stdin 读 CSV（默认取工作树外的 /tmp 副本），只挑 https=1 的行，
每节点一次握手 + 一次 /hello；ver 不同判定口径一致。输出 JSON 到 stdout。
"""
import csv
import json
import socket
import ssl
import sys
import time

UA = "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/537.36 Chrome/158.0.0.0 Safari/537.36"


def hello(host: str, port: int, timeout: float = 6.0) -> dict:
    ctx = ssl.create_default_context()
    t0 = time.monotonic()
    try:
        with socket.create_connection((host, port), timeout=timeout) as raw:
            with ctx.wrap_socket(raw, server_hostname=host) as tls:
                cert = tls.getpeercert()
                subj = dict(x[0] for x in cert.get("subject", []))
                ms = round((time.monotonic() - t0) * 1000)
                tls.sendall(
                    f"GET /hello HTTP/1.1\r\nHost: {host}:{port}\r\n"
                    f"User-Agent: {UA}\r\nConnection: close\r\n\r\n".encode()
                )
                buf = b""
                while len(buf) < 4096:
                    chunk = tls.recv(4096)
                    if not chunk:
                        break
                    buf += chunk
                line = buf.split(b"\r\n", 1)[0].decode("latin1")
                body = buf.split(b"\r\n\r\n", 1)[-1].decode("latin1").strip()
                return {"ok": True, "status_line": line, "body": body[:40],
                        "tls": tls.version(), "cn": subj.get("commonName"), "ms": ms}
    except Exception as exc:
        return {"ok": False, "error": f"{type(exc).__name__}: {exc}"}


def main() -> list[dict]:
    rows = list(csv.DictReader(sys.stdin))
    out = []
    for row in rows:
        if row.get("https") != "1":
            continue
        host_port = row["host"]
        host, port = host_port.rsplit(":", 1)
        out.append({"id": row["id"], "ver": row["ver"], "host": host_port,
                    "province": row.get("province"), "city": row.get("city"),
                    "sponsor": row.get("sponsor"), "hello": hello(host, int(port))})
    return out


print(json.dumps(main(), ensure_ascii=False, indent=1))
