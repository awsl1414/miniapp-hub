#!/usr/bin/env python3
"""只观测：WS 服务端空闲关闭的时机与关闭形态。单连接轮询，最长 40s。"""
import base64,json,os,select,socket,ssl,struct,time
HOST="node-103-27-27-20.speedtest.cn";IP="103.27.27.20";PORT=51090
def ctx():
    c=ssl.create_default_context();c.check_hostname=False;c.verify_mode=ssl.CERT_NONE;return c
def conn():
    raw=socket.create_connection((IP,PORT),timeout=8)
    s=ctx().wrap_socket(raw,server_hostname=HOST);s.settimeout(8)
    key=base64.b64encode(os.urandom(16)).decode()
    s.sendall((f"GET /ws HTTP/1.1\r\nHost: {HOST}:{PORT}\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Key: {key}\r\nSec-WebSocket-Version: 13\r\n\r\n").encode())
    buf=b""
    while b"\r\n\r\n" not in buf:
        d=s.recv(4096)
        if not d: raise EOFError("eof during handshake")
        buf+=d
    return s
def frame(op,payload=b""):
    b=bytearray();b.append(0x80|op);n=len(payload)
    if n<126:b.append(0x80|n)
    else:b.append(0x80|126);b+=struct.pack(">H",n)
    k=os.urandom(4);b+=k;b+=bytes(c^k[i%4] for i,c in enumerate(payload));return bytes(b)
out={"polls":[]}
s=conn();t0=time.monotonic()
closed=None
for i in range(45):
    r,_,_=select.select([s],[],[],1.0)
    if r:
        try:
            d=s.recv(64)
        except Exception as e:
            out["polls"].append({"t_s":round(time.monotonic()-t0,2),"err":f"{type(e).__name__}: {e}"})
            closed=round(time.monotonic()-t0,2);break
        out["polls"].append({"t_s":round(time.monotonic()-t0,2),"recv_hex":d.hex(),"len":len(d)})
        if not d:
            closed=round(time.monotonic()-t0,2);break
        if d[0]&0x0f==0x8:
            closed=round(time.monotonic()-t0,2);break
out["closed_at_s"]=closed
s.close()
# second scenario: ping at 25s, then idle again
s=conn();t0=time.monotonic();time.sleep(25)
try:
    s.sendall(frame(0x1,b"PING 1"));s.settimeout(3);d=s.recv(64)
    out["ping_at_25s"]={"ok":True,"hex":d.hex()}
except Exception as e:
    out["ping_at_25s"]={"ok":False,"err":f"{type(e).__name__}: {e}"}
s.close()
print(json.dumps(out,ensure_ascii=False,indent=1))
