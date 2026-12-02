#!/usr/bin/env python3
"""对 nodes-api 下发的 HTTPS 节点做只读连通性核对。

每个节点一次 TLS 握手 + 一次 GET /hello，不开 WS、不下载、不压测。
输入既可以是 `fetch_https_nodes.py` 的完整响应，也可以是裸节点数组；
输出 JSON 到 stdout。依赖 openssl CLI 与 Python 标准库。
"""
import http.client
import json
import ssl
import socket
import sys

UA = "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/537.36 Chrome/158.0.0.0 Safari/537.36"


def handshake(host: str, port: int, timeout: float = 6.0) -> dict:
    """默认信任库握手，记录协议版本、证书主体与校验结果。"""
    ctx = ssl.create_default_context()
    try:
        with socket.create_connection((host, port), timeout=timeout) as raw:
            with ctx.wrap_socket(raw, server_hostname=host) as tls:
                cert = tls.getpeercert()
                return {
                    "ok": True,
                    "tls": tls.version(),
                    "alpn": tls.selected_alpn_protocol(),
                    "subject": dict(x[0] for x in cert.get("subject", [])),
                    "issuer_org": dict(x[0] for x in cert.get("issuer", [])).get("organizationName"),
                    "not_after": cert.get("notAfter"),
                }
    except Exception as exc:
        return {"ok": False, "error": f"{type(exc).__name__}: {exc}"}


def hello(host: str, port: int, timeout: float = 6.0) -> dict:
    ctx = ssl.create_default_context()
    conn = http.client.HTTPSConnection(host, port, timeout=timeout, context=ctx)
    try:
        conn.request("GET", "/hello", headers={"User-Agent": UA, "Host": f"{host}:{port}"})
        resp = conn.getresponse()
        return {"status": resp.status, "body": resp.read(32).decode("latin1")}
    except Exception as exc:
        return {"error": f"{type(exc).__name__}: {exc}"}
    finally:
        conn.close()


def main(nodes: list[dict]) -> list[dict]:
    out = []
    for node in nodes:
        host = node["host"].rsplit(":", 1)[0]
        port = int(node["host"].rsplit(":", 1)[1])
        out.append(
            {
                "id": node["id"],
                "host": node["host"],
                "https_flag": node.get("https"),
                "tls": handshake(host, port),
                "hello": hello(host, port),
            }
        )
    return out


if __name__ == "__main__":
    raw = json.load(sys.stdin)
    print(json.dumps(main(raw.get("data", raw)), ensure_ascii=False, indent=1))
