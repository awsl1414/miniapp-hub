#!/usr/bin/env python3
"""只观测：permessage-deflate 协商、Host 变体、二进制 1MiB 回显、断连后节点状态。"""
import base64,json,os,socket,ssl,struct,time
HOST="node-103-27-27-20.speedtest.cn";IP="103.27.27.20";PORT=51090
def ctx():
    c=ssl.create_default_context();c.check_hostname=False;c.verify_mode=ssl.CERT_NONE;return c
def hs(path="/ws",extra=None,host_header=None):
    raw=socket.create_connection((IP,PORT),timeout=8)
    s=ctx().wrap_socket(raw,server_hostname=HOST);s.settimeout(8)
    key=base64.b64encode(os.urandom(16)).decode()
    lines=[f"GET {path} HTTP/1.1",f"Host: {host_header or HOST+':'+str(PORT)}","Upgrade: websocket","Connection: Upgrade",
           f"Sec-WebSocket-Key: {key}","Sec-WebSocket-Version: 13"]
    if extra: lines+=extra
    s.sendall(("\r\n".join(lines)+"\r\n\r\n").encode())
    buf=b""
    while b"\r\n\r\n" not in buf:
        d=s.recv(4096)
        if not d: break
        buf+=d
    return s,buf
res={}
s,buf=hs(extra=["Sec-WebSocket-Extensions: permessage-deflate; client_max_window_bits"])
res["deflate"]={"status":buf.split(b"\r\n")[0].decode(),"headers":[l.decode("latin1") for l in buf.split(b"\r\n") if b":" in l]}
s.close()
s,buf=hs(host_header=HOST)
res["host_no_port"]={"status":buf.split(b"\r\n")[0].decode()}
s.close()
s,buf=hs(path="/ws?ver=2&x=1")
res["query_params"]={"status":buf.split(b"\r\n")[0].decode()}
s.close()
# 1 MiB binary echo (single frame, over low-intensity cap; one sample for framing only)
def frame(op,payload):
    b=bytearray();b.append(0x80|op);n=len(payload)
    if n<126:b.append(0x80|n)
    elif n<65536:b.append(0x80|126);b+=struct.pack(">H",n)
    else:b.append(0x80|127);b+=struct.pack(">Q",n)
    k=os.urandom(4);b+=k;b+=bytes(c^k[i%4] for i,c in enumerate(payload));return bytes(b)
def rframe(s,timeout=15):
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
    if m:d=bytes(c^k[i%4] for i,c in enumerate(d))
    return op,d
s,buf=hs();payload=b"\x01"*(1024*1024)
t0=time.perf_counter();s.sendall(frame(0x2,payload))
try:
    op,d=rframe(s,20);res["binary_1m"]={"opcode":op,"len":len(d),"echo":d==payload,"ms":round((time.perf_counter()-t0)*1000,1)}
except Exception as e:res["binary_1m"]={"err":f"{type(e).__name__}: {e}"}
s.close()
print(json.dumps(res,ensure_ascii=False,indent=1))
