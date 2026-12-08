#!/usr/bin/env python3
"""补充 WS 语义探测（低强度，每类 <= 5 轮，单帧 <= 64KB）。"""
import base64, json, os, socket, ssl, struct, time
HOST="node-103-27-27-20.speedtest.cn"; IP="103.27.27.20"; PORT=51090
UA="Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/537.36 Chrome/158.0.0.0 Safari/537.36"

def frame(op, payload, masked=True, fin=True):
    b=bytearray(); b.append((0x80 if fin else 0)|op); n=len(payload)
    bit=0x80 if masked else 0
    if n<126: b.append(bit|n)
    elif n<65536: b.append(bit|126); b+=struct.pack(">H",n)
    else: b.append(bit|127); b+=struct.pack(">Q",n)
    if masked:
        k=os.urandom(4); b+=k; b+=bytes(c^k[i%4] for i,c in enumerate(payload))
    else: b+=payload
    return bytes(b)

def read_frame(s, timeout=3.0):
    s.settimeout(timeout)
    def rn(n):
        buf=b""
        while len(buf)<n:
            c=s.recv(n-len(buf))
            if not c: raise EOFError("eof")
            buf+=c
        return buf
    h=rn(2); op=h[0]&0x0f; m=bool(h[1]&0x80); ln=h[1]&0x7f
    if ln==126: ln=struct.unpack(">H",rn(2))[0]
    elif ln==127: ln=struct.unpack(">Q",rn(8))[0]
    k=rn(4) if m else b""; d=rn(ln) if ln else b""
    if m: d=bytes(c^k[i%4] for i,c in enumerate(d))
    return {"opcode":op,"len":ln,"data":d}

def conn(path="/ws", subproto=None):
    raw=socket.create_connection((IP,PORT),timeout=8)
    c=ssl.create_default_context(); c.check_hostname=False; c.verify_mode=ssl.CERT_NONE
    s=c.wrap_socket(raw,server_hostname=HOST); s.settimeout(8)
    key=base64.b64encode(os.urandom(16)).decode()
    lines=[f"GET {path} HTTP/1.1",f"Host: {HOST}:{PORT}","Upgrade: websocket","Connection: Upgrade",
           f"Sec-WebSocket-Key: {key}","Sec-WebSocket-Version: 13","Origin: https://www.speedtest.cn",f"User-Agent: {UA}"]
    if subproto: lines.append(f"Sec-WebSocket-Protocol: {subproto}")
    s.sendall(("\r\n".join(lines)+"\r\n\r\n").encode())
    buf=b""
    while b"\r\n\r\n" not in buf and len(buf)<16384:
        c2=s.recv(4096)
        if not c2: break
        buf+=c2
    head=buf.split(b"\r\n\r\n")[0].decode("utf-8","replace")
    return s, head

def scenario(name, steps):
    s, head = conn()
    out={"scenario":name,"status_line":head.split("\r\n")[0],"headers":{}, "steps":[]}
    for ln in head.split("\r\n")[1:]:
        k,_,v=ln.partition(":"); out["headers"][k.strip().lower()]=v.strip()
    try:
        for st in steps:
            kind, val = st
            t0=time.perf_counter()
            if kind=="text": s.sendall(frame(0x1, val.encode()))
            elif kind=="raw": s.sendall(val)
            elif kind=="bin": s.sendall(frame(0x2, val))
            fr=read_frame(s,4.0)
            out["steps"].append({"sent":kind,"opcode":fr["opcode"],"len":fr["len"],
                                 "data_hex":fr["data"][:64].hex(),"data_text":fr["data"][:64].decode("latin1"),
                                 "rtt_ms":round((time.perf_counter()-t0)*1000,1)})
    except Exception as e:
        out["error"]=f"{type(e).__name__}: {e}"
    finally:
        try: s.close()
        except Exception: pass
    return out

res=[]
res.append(scenario("endDownload_after_ping", [("text",f"PING {int(time.time()*1000)}"),("text","endDownload"),("text",f"PING {int(time.time()*1000)}")]))
res.append(scenario("PING_no_ts", [("text","PING"),("text","PING x"),("text","ping 1")]))
res.append(scenario("garbage_text", [("text","hello"),("text","{}"),("text","ERROR")]))
res.append(scenario("binary_zero_64k", [("bin",b"\x00"*65536)]))
res.append(scenario("unmasked_ping", [("raw",frame(0x1,b"PING 12345",masked=False))]))
print(json.dumps(res,ensure_ascii=False,indent=1))
