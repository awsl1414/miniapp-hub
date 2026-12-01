#!/usr/bin/env python3
"""只观测：WS 上若干候选文本命令是否触发非回显行为（每命令 1 帧）。"""
import base64,json,os,socket,ssl,struct,time
HOST="node-103-27-27-20.speedtest.cn";IP="103.27.27.20";PORT=51090
def frame(op,payload):
    b=bytearray();b.append(0x80|op);n=len(payload)
    if n<126:b.append(0x80|n)
    else:b.append(0x80|126);b+=struct.pack(">H",n)
    k=os.urandom(4);b+=k;b+=bytes(c^k[i%4] for i,c in enumerate(payload));return bytes(b)
def rframe(s,timeout=1.5):
    s.settimeout(timeout)
    def rn(n):
        buf=b""
        while len(buf)<n:
            c=s.recv(n-len(buf))
            if not c:raise EOFError("eof")
            buf+=c
        return buf
    h=rn(2);op=h[0]&0x0f;m=bool(h[1]&0x80);ln=h[1]&0x7f
    if ln==126:ln=struct.unpack(">H",rn(2))[0]
    elif ln==127:ln=struct.unpack(">Q",rn(8))[0]
    k=rn(4) if m else b"";d=rn(ln) if ln else b""
    if m:d=bytes(c^k[i%4] for i,c in enumerate(d))
    return op,d
def ws():
    raw=socket.create_connection((IP,PORT),timeout=8)
    c=ssl.create_default_context();c.check_hostname=False;c.verify_mode=ssl.CERT_NONE
    s=c.wrap_socket(raw,server_hostname=HOST)
    key=base64.b64encode(os.urandom(16)).decode()
    s.sendall((f"GET /ws HTTP/1.1\r\nHost: {HOST}:{PORT}\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Key: {key}\r\nSec-WebSocket-Version: 13\r\n\r\n").encode())
    buf=b""
    while b"\r\n\r\n" not in buf: buf+=s.recv(4096)
    return s
cmds=["HI","download","DOWNLOAD 1024","download 1024","upload","start","GET /download?size=1024","{}","ver 2","PING"]
out=[]
for cmd in cmds:
    s=ws(); rec={"cmd":cmd}
    try:
        s.sendall(frame(0x1,cmd.encode()))
        got=[]
        for _ in range(2):
            try:
                op,d=rframe(s,1.2); got.append({"opcode":op,"len":len(d),"text":d[:64].decode("latin1")})
                if len(d)>200: break
            except socket.timeout:
                got.append({"note":"no-more-frames"});break
            except Exception as e:
                got.append({"err":f"{type(e).__name__}:{e}"});break
        rec["recv"]=got
    except Exception as e:
        rec["err"]=f"{type(e).__name__}: {e}"
    finally: s.close()
    out.append(rec)
    time.sleep(0.2)
print(json.dumps(out,ensure_ascii=False,indent=1))
