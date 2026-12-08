#!/usr/bin/env python3
"""低强度 WS 探测：握手、PING/HI/二进制帧、关闭码。只观测，不做吞吐。"""
import base64, json, os, socket, ssl, struct, sys, time

HOST = "node-103-27-27-20.speedtest.cn"
IP = "103.27.27.20"
PORT = 51090
UA = "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/537.36 Chrome/158.0.0.0 Safari/537.36"

def mask_frame(opcode, payload, fin=True):
    b = bytearray()
    b.append((0x80 if fin else 0) | opcode)
    n = len(payload)
    if n < 126:
        b.append(0x80 | n)
    elif n < 65536:
        b.append(0x80 | 126); b += struct.pack(">H", n)
    else:
        b.append(0x80 | 127); b += struct.pack(">Q", n)
    key = os.urandom(4)
    b += key
    b += bytes(c ^ key[i % 4] for i, c in enumerate(payload))
    return bytes(b)

def read_frame(sock, timeout):
    sock.settimeout(timeout)
    def recvn(n):
        buf = b""
        while len(buf) < n:
            c = sock.recv(n - len(buf))
            if not c:
                raise EOFError("eof")
            buf += c
        return buf
    h = recvn(2)
    fin = bool(h[0] & 0x80); opcode = h[0] & 0x0F
    masked = bool(h[1] & 0x80); ln = h[1] & 0x7F
    if ln == 126: ln = struct.unpack(">H", recvn(2))[0]
    elif ln == 127: ln = struct.unpack(">Q", recvn(8))[0]
    key = recvn(4) if masked else b""
    data = recvn(ln) if ln else b""
    if masked:
        data = bytes(c ^ key[i % 4] for i, c in enumerate(data))
    return {"fin": fin, "opcode": opcode, "len": ln, "data": data}

def connect(path="/ws", extra_headers=None):
    raw = socket.create_connection((IP, PORT), timeout=8)
    ctx = ssl.create_default_context(); ctx.check_hostname = False; ctx.verify_mode = ssl.CERT_NONE
    t = ctx.wrap_socket(raw, server_hostname=HOST)
    t.settimeout(8)
    key = base64.b64encode(os.urandom(16)).decode()
    hdrs = [
        f"GET {path} HTTP/1.1",
        f"Host: {HOST}:{PORT}",
        "Upgrade: websocket",
        "Connection: Upgrade",
        f"Sec-WebSocket-Key: {key}",
        "Sec-WebSocket-Version: 13",
        "Origin: https://www.speedtest.cn",
        f"User-Agent: {UA}",
    ]
    if extra_headers:
        hdrs += extra_headers
    req = "\r\n".join(hdrs) + "\r\n\r\n"
    t.sendall(req.encode())
    data = b""
    while b"\r\n\r\n" not in data and len(data) < 16384:
        c = t.recv(4096)
        if not c: break
        data += c
    head, _, rest = data.partition(b"\r\n\r\n")
    return t, head.decode("utf-8", "replace"), rest, key

def parse_headers(head):
    lines = head.split("\r\n")
    out = {"status_line": lines[0], "headers": {}}
    for ln in lines[1:]:
        k, _, v = ln.partition(":")
        out["headers"][k.strip().lower()] = v.strip()
    return out

def probe_ping(text="PING", rounds=3, gap_ms=0):
    t, head, rest, key = connect()
    rec = {"handshake": parse_headers(head), "key": key, "frames": []}
    # 101 之后服务端不主动发帧；若这里非空，说明协议有首帧，需另行记录。
    rec["leftover_after_101_hex"] = rest[:64].hex()
    try:
        for i in range(rounds):
            payload = f"{text} {int(time.time()*1000)}".encode()
            t0 = time.perf_counter()
            t.sendall(mask_frame(0x1, payload))
            fr = read_frame(t, 3.0)
            dt = (time.perf_counter() - t0) * 1000
            rec["frames"].append({
                "round": i, "sent_hex": payload.hex(), "sent_text": payload.decode("latin1"),
                "opcode": fr["opcode"], "len": fr["len"], "data_hex": fr["data"][:128].hex(),
                "data_text": fr["data"][:128].decode("latin1"), "rtt_ms": round(dt, 1),
            })
            if gap_ms: time.sleep(gap_ms/1000)
    except Exception as e:
        rec["error"] = f"{type(e).__name__}: {e}"
    finally:
        try:
            t.sendall(mask_frame(0x8, struct.pack(">H", 1000)))
            fr = read_frame(t, 2.0)
            rec["close_reply"] = {"opcode": fr["opcode"], "len": fr["len"], "data_hex": fr["data"].hex()}
        except Exception as e:
            rec["close_reply_error"] = f"{type(e).__name__}: {e}"
        t.close()
    return rec

def probe_binary(nbytes=1024, rounds=1):
    t, head, rest, key = connect()
    rec = {"handshake": parse_headers(head), "frames": []}
    try:
        for i in range(rounds):
            payload = os.urandom(nbytes)
            t0 = time.perf_counter()
            t.sendall(mask_frame(0x2, payload))
            fr = read_frame(t, 3.0)
            rec["frames"].append({"round": i, "sent_len": nbytes, "opcode": fr["opcode"],
                                  "len": fr["len"], "data_hex": fr["data"][:64].hex(),
                                  "rtt_ms": round((time.perf_counter()-t0)*1000, 1)})
    except Exception as e:
        rec["error"] = f"{type(e).__name__}: {e}"
    finally:
        t.close()
    return rec

def probe_upload(nbytes=65536, rounds=1):
    # 模拟下载/上传共存场景：发若干 PING + 一帧二进制，观测回执
    t, head, rest, key = connect()
    rec = {"handshake": parse_headers(head), "events": []}
    try:
        t.sendall(mask_frame(0x1, f"PING {int(time.time()*1000)}".encode()))
        fr = read_frame(t, 3.0)
        rec["events"].append({"step": "ping", "opcode": fr["opcode"], "len": fr["len"],
                              "data_hex": fr["data"][:64].hex(), "data_text": fr["data"][:64].decode("latin1")})
        payload = b"X" * nbytes
        t0 = time.perf_counter()
        t.sendall(mask_frame(0x2, payload))
        rec["events"].append({"step": "binary_send", "sent_len": nbytes, "sent_ms": 0})
        fr = read_frame(t, 5.0)
        rec["events"].append({"step": "binary_reply", "opcode": fr["opcode"], "len": fr["len"],
                              "data_hex": fr["data"][:64].hex(), "rtt_ms": round((time.perf_counter()-t0)*1000, 1)})
        t.sendall(mask_frame(0x1, f"PING {int(time.time()*1000)}".encode()))
        fr = read_frame(t, 3.0)
        rec["events"].append({"step": "ping_after", "opcode": fr["opcode"], "len": fr["len"],
                              "data_hex": fr["data"][:64].hex(), "data_text": fr["data"][:64].decode("latin1")})
    except Exception as e:
        rec["error"] = f"{type(e).__name__}: {e}"
    finally:
        t.close()
    return rec

if __name__ == "__main__":
    out = {"host": f"{HOST}:{PORT}", "ip": IP, "ts": time.strftime("%Y-%m-%dT%H:%M:%S%z")}
    out["ping3"] = probe_ping("PING", 3)
    out["hi1"] = probe_ping("HI", 1)
    out["binary"] = probe_binary(1024, 1)
    out["upload64k"] = probe_upload(65536, 1)
    print(json.dumps(out, ensure_ascii=False, indent=2))
