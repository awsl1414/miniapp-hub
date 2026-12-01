#!/usr/bin/env python3
"""只观测：HTTP/1.1 与 HTTP/2 的 ALPN、分块回显大小、WS 未掩码二进制、OPCODE 10 回执。"""
import base64,json,os,socket,ssl,struct,time,http.client
HOST="node-103-27-27-20.speedtest.cn";IP="103.27.27.20";PORT=51090
res={}
c=ssl.create_default_context();c.check_hostname=False;c.verify_mode=ssl.CERT_NONE
c.set_alpn_protocols(["h2","http/1.1"])
raw=socket.create_connection((IP,PORT),timeout=8);s=c.wrap_socket(raw,server_hostname=HOST)
res["alpn"]=s.selected_alpn_protocol()
res["tls_version"]=s.version()
s.close()
# 16KB / 64KB / 256KB? spec says <=64KB per payload; check echo frame count for 64KB
def frame(op,payload,masked=True):
    b=bytearray();b.append(0x80|op);n=len(payload);m=0x80 if masked else 0
    if n<126:b.append(m|n)
    elif n<65536:b.append(m|126);b+=struct.pack(">H",n)
    else:b.append(m|127);b+=struct.pack(">Q",n)
    if masked:
        k=os.urandom(4);b+=k;b+=bytes(x^k[i%4] for i,x in enumerate(payload))
    else:b+=payload
    return bytes(b)
def read_frame(s,timeout=8):
    s.settimeout(timeout)
    def rn(n):
        buf=b""
        while len(buf)<n:
            d=s.recv(n-len(buf))
            if not d:raise EOFError("eof")
            buf+=d
        return buf
    h=rn(2);op=h[0]&0x0f;m=bool(h[1]&0x80);ln=h[1]&0x7f
    if ln==126:ln=struct.unpack(">H",rn(2))[0]
    elif ln==127:ln=struct.unpack(">Q",rn(8))[0]
    k=rn(4) if m else b"";d=rn(ln) if ln else b""
    if m:d=bytes(x^k[i%4] for i,x in enumerate(d))
    return op,d,bool(h[0]&0x80)
def ws():
    raw=socket.create_connection((IP,PORT),timeout=8)
    cc=ssl.create_default_context();cc.check_hostname=False;cc.verify_mode=ssl.CERT_NONE
    ss=cc.wrap_socket(raw,server_hostname=HOST)
    key=base64.b64encode(os.urandom(16)).decode()
    ss.sendall((f"GET /ws HTTP/1.1\r\nHost: {HOST}:{PORT}\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Key: {key}\r\nSec-WebSocket-Version: 13\r\n\r\n").encode())
    buf=b""
    while b"\r\n\r\n" not in buf: buf+=ss.recv(4096)
    return ss
# unmasked binary
s=ws()
try:
    s.sendall(frame(0x2,b"\x01"*100,masked=False))
    op,d,fin=read_frame(s,3);res["unmasked_binary"]={"opcode":op,"len":len(d),"text":d.decode("latin1")}
except Exception as e:res["unmasked_binary"]={"err":f"{type(e).__name__}: {e}"}
s.close()
# binary 64KB: how many frames come back?
s=ws();payload=os.urandom(65536);t0=time.perf_counter();s.sendall(frame(0x2,payload))
frames=[]
try:
    while True:
        op,d,fin=read_frame(s,3);frames.append({"opcode":op,"len":len(d),"fin":fin})
        if op==2 and len(d)==65536: break
        if len(frames)>5: break
except Exception as e: frames.append({"err":f"{type(e).__name__}: {e}"})
res["binary_64k_frames"]={"count":len(frames),"frames":frames,"ms":round((time.perf_counter()-t0)*1000,1)}
s.close()
# 256KB binary echo (over 64KB spec but single frame; note in report)
s=ws();payload=os.urandom(262144);t0=time.perf_counter();s.sendall(frame(0x2,payload))
try:
    op,d,fin=read_frame(s,8);res["binary_256k"]={"opcode":op,"len":len(d),"echo":d==payload,"fin":fin,"ms":round((time.perf_counter()-t0)*1000,1)}
except Exception as e:res["binary_256k"]={"err":f"{type(e).__name__}: {e}"}
s.close()
print(json.dumps(res,ensure_ascii=False,indent=1))
