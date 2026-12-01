#!/usr/bin/env python3
"""跨节点核对：第二个健康节点上的 /hello、/download、/upload 回执与 WS 回显；外加 30s 空闲。"""
import base64,json,os,socket,ssl,struct,time,http.client
NODES=[("node-116-77-75-235.speedtest.cn","116.77.75.235"),("node-111-20-163-124.speedtest.cn","111.20.163.124")]
PORT=51090
UA="Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/537.36 Chrome/158.0.0.0 Safari/537.36"
def ctx():
    c=ssl.create_default_context();c.check_hostname=False;c.verify_mode=ssl.CERT_NONE;return c
def http_req(host,ip,method,path,body=None,read=64,timeout=10):
    conn=http.client.HTTPSConnection(ip,PORT,timeout=timeout,context=ctx());conn.host=host
    h={"Host":host,"User-Agent":UA}
    if body is not None:h["Content-Type"]="application/octet-stream"
    t0=time.perf_counter()
    try:
        conn.request(method,path,body=body,headers=h)
        r=conn.getresponse();d=r.read(read)
        return {"status":r.status,"ms":round((time.perf_counter()-t0)*1000,1),
                "cl":r.getheader("content-length"),"ct":r.getheader("content-type"),
                "body":d[:48].decode("latin1")}
    finally:conn.close()
def frame(op,payload):
    b=bytearray();b.append(0x80|op);n=len(payload)
    if n<126:b.append(0x80|n)
    elif n<65536:b.append(0x80|126);b+=struct.pack(">H",n)
    else:b.append(0x80|127);b+=struct.pack(">Q",n)
    k=os.urandom(4);b+=k;b+=bytes(c^k[i%4] for i,c in enumerate(payload));return bytes(b)
def rframe(s,timeout=3):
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
def ws(host,ip,timeout=8):
    raw=socket.create_connection((ip,PORT),timeout=timeout)
    s=ctx().wrap_socket(raw,server_hostname=host);s.settimeout(timeout)
    key=base64.b64encode(os.urandom(16)).decode()
    s.sendall((f"GET /ws HTTP/1.1\r\nHost: {host}:{PORT}\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Key: {key}\r\nSec-WebSocket-Version: 13\r\nOrigin: https://www.speedtest.cn\r\n\r\n").encode())
    buf=b""
    while b"\r\n\r\n" not in buf:
        c=s.recv(4096)
        if not c:break
        buf+=c
    return s,buf.split(b"\r\n")[0].decode()
out={}
for host,ip in NODES:
    rec={}
    rec["hello"]=http_req(host,ip,"GET","/hello")
    rec["download_size_1024_head"]=http_req(host,ip,"HEAD","/download?size=1024")
    rec["download_size_65536_read"]=http_req(host,ip,"GET","/download?size=65536",read=65536)
    rec["upload_1024"]=http_req(host,ip,"POST","/upload?r=1",body=os.urandom(1024))
    rec["upload_65536"]=http_req(host,ip,"POST","/upload?r=2",body=os.urandom(65536))
    s,status=ws(host,ip);rec["ws_status"]=status
    try:
        p=b"PING 123";t0=time.perf_counter();s.sendall(frame(0x1,p));op,d=rframe(s)
        rec["ws_ping"]={"opcode":op,"echo_equal":d==p,"rtt_ms":round((time.perf_counter()-t0)*1000,2)}
    except Exception as e:rec["ws_ping"]={"err":f"{type(e).__name__}: {e}"}
    s.close()
    out[host]=rec
# 30s 空闲（同一首个节点）
host,ip="node-103-27-27-20.speedtest.cn","103.27.27.20"
s,status=ws(host,ip,timeout=40);t0=time.perf_counter()
idle={"status":status,"idle_seconds":30}
try:
    s.settimeout(30.5)
    data=s.recv(16)
    idle["recv_while_idle"]=data.hex()
except socket.timeout:
    idle["recv_while_idle"]=None
except Exception as e:
    idle["err_while_idle"]=f"{type(e).__name__}: {e}"
try:
    s.sendall(frame(0x1,b"PING 999"))
    op,d=rframe(s,4);idle["after_idle_ping"]={"opcode":op,"echo_equal":d==b"PING 999","elapsed_s":round(time.perf_counter()-t0,1)}
except Exception as e:
    idle["after_idle_ping"]={"err":f"{type(e).__name__}: {e}"}
s.close()
out["idle_30s"]=idle
print(json.dumps(out,ensure_ascii=False,indent=1))
