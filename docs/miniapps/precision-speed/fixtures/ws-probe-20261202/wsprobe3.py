#!/usr/bin/env python3
"""补充：控制帧、子协议、Origin、空闲、路径变体、下载字节内容。"""
import base64,json,os,socket,ssl,struct,time,http.client
HOST="node-103-27-27-20.speedtest.cn";IP="103.27.27.20";PORT=51090
UA="Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/537.36 Chrome/158.0.0.0 Safari/537.36"
def frame(op,payload=b"",masked=True):
    b=bytearray();b.append(0x80|op);n=len(payload);bit=0x80 if masked else 0
    if n<126:b.append(bit|n)
    elif n<65536:b.append(bit|126);b+=struct.pack(">H",n)
    else:b.append(bit|127);b+=struct.pack(">Q",n)
    if masked:
        k=os.urandom(4);b+=k;b+=bytes(c^k[i%4] for i,c in enumerate(payload))
    else:b+=payload
    return bytes(b)
def read_frame(s,timeout=3.0):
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
    return {"fin":bool(h[0]&0x80),"opcode":op,"len":ln,"data":d}
def hs(path="/ws",origin=True,subproto=None,extra=None):
    raw=socket.create_connection((IP,PORT),timeout=8)
    c=ssl.create_default_context();c.check_hostname=False;c.verify_mode=ssl.CERT_NONE
    s=c.wrap_socket(raw,server_hostname=HOST);s.settimeout(8)
    key=base64.b64encode(os.urandom(16)).decode()
    lines=[f"GET {path} HTTP/1.1",f"Host: {HOST}:{PORT}","Upgrade: websocket","Connection: Upgrade",
           f"Sec-WebSocket-Key: {key}","Sec-WebSocket-Version: 13",f"User-Agent: {UA}"]
    if origin: lines.append("Origin: https://www.speedtest.cn")
    if subproto: lines.append(f"Sec-WebSocket-Protocol: {subproto}")
    if extra: lines+=extra
    s.sendall(("\r\n".join(lines)+"\r\n\r\n").encode())
    buf=b""
    while b"\r\n\r\n" not in buf and len(buf)<16384:
        c2=s.recv(4096)
        if not c2:break
        buf+=c2
    head=buf.split(b"\r\n\r\n")[0].decode("utf-8","replace")
    return s,head
def hdrs(head):
    out={}
    for ln in head.split("\r\n")[1:]:
        k,_,v=ln.partition(":");out[k.strip().lower()]=v.strip()
    return out
res={}
# 1 control ping
s,head=hs();res["control_ping"]={"status":head.split("\r\n")[0],"headers":hdrs(head)}
try:
    s.sendall(frame(0x9,b"abc"))
    fr=read_frame(s,3);res["control_ping"]["reply"]={"opcode":fr["opcode"],"len":fr["len"],"data_hex":fr["data"].hex()}
except Exception as e:res["control_ping"]["err"]=f"{type(e).__name__}: {e}"
s.close()
# 2 idle 10s then ping
s,head=hs();res["idle10s"]={"status":head.split("\r\n")[0]}
t0=time.perf_counter();time.sleep(10)
try:
    s.sendall(frame(0x1,b"PING 111"))
    fr=read_frame(s,4);res["idle10s"]["reply"]={"opcode":fr["opcode"],"data_text":fr["data"][:40].decode("latin1"),"wait_ms":round((time.perf_counter()-t0)*1000,1)}
except Exception as e:res["idle10s"]["err"]=f"{type(e).__name__}: {e}"
s.close()
# 3 query params
for q in ("/ws?ver=2","/ws/","/ws?x=1"):
    try:
        s,head=hs(path=q);res[f"path_{q}"]={"status":head.split("\r\n")[0],"headers":hdrs(head)};s.close()
    except Exception as e:res[f"path_{q}"]={"err":f"{type(e).__name__}: {e}"}
# 4 no origin
s,head=hs(origin=False);res["no_origin"]={"status":head.split("\r\n")[0],"headers":hdrs(head)}
try:
    s.sendall(frame(0x1,b"PING 1"));fr=read_frame(s,3);res["no_origin"]["reply"]={"opcode":fr["opcode"],"data_text":fr["data"][:40].decode("latin1")}
except Exception as e:res["no_origin"]["err"]=f"{type(e).__name__}: {e}"
s.close()
# 5 subprotocol
s,head=hs(subproto="speedtest");res["subproto"]={"status":head.split("\r\n")[0],"headers":hdrs(head)};s.close()
# 6 no upgrade GET
c=ssl.create_default_context();c.check_hostname=False;c.verify_mode=ssl.CERT_NONE
conn=http.client.HTTPSConnection(IP,PORT,timeout=8,context=c);conn.host=HOST
conn.request("GET","/ws",headers={"Host":HOST,"User-Agent":UA})
r=conn.getresponse();body=r.read(64)
res["plain_ws_get"]={"status":r.status,"body":body.decode("latin1"),"headers":{k.lower():v for k,v in r.getheaders()}}
conn.close()
# 7 download bytes content
conn=http.client.HTTPSConnection(IP,PORT,timeout=10,context=c);conn.host=HOST
conn.request("GET","/download?size=65536",headers={"Host":HOST,"User-Agent":UA})
r=conn.getresponse();d=r.read(70000)
zeros=d.count(b"\x00")
res["download_content"]={"status":r.status,"len":len(d),"zero_bytes":zeros,"nonzero_sample_hex":bytes(x for x in d if x)[:64].hex()}
conn.close()
# 8 upload GET method
conn=http.client.HTTPSConnection(IP,PORT,timeout=8,context=c);conn.host=HOST
conn.request("GET","/upload",headers={"Host":HOST,"User-Agent":UA})
r=conn.getresponse();res["upload_get"]={"status":r.status,"body":r.read(64).decode("latin1")}
conn.close()
print(json.dumps(res,ensure_ascii=False,indent=1))
