#!/usr/bin/env python3
"""低强度往返样本：每类 <=5 轮，单次 <=64KB，记录字节与耗时。"""
import hashlib, json, os, ssl, time, http.client, base64, socket, struct

HOST="node-103-27-27-20.speedtest.cn"; IP="103.27.27.20"; PORT=51090
UA="Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/537.36 Chrome/158.0.0.0 Safari/537.36"
def ctx():
    c=ssl.create_default_context(); c.check_hostname=False; c.verify_mode=ssl.CERT_NONE; return c

def http_req(method, path, body=None, read_all_limit=70000, timeout=10):
    conn=http.client.HTTPSConnection(IP,PORT,timeout=timeout,context=ctx()); conn.host=HOST
    h={"Host":HOST,"User-Agent":UA,"Origin":"https://www.speedtest.cn"}
    if body is not None: h["Content-Type"]="application/octet-stream"
    t0=time.perf_counter()
    try:
        conn.request(method,path,body=body,headers=h)
        r=conn.getresponse()
        chunks=[]; total=0
        while True:
            c=r.read(16384)
            if not c: break
            chunks.append(c); total+=len(c)
            if total>=read_all_limit: break
        dt=(time.perf_counter()-t0)*1000
        hs={k.lower():v for k,v in r.getheaders()}
        data=b"".join(chunks)[:total]
        return {"status":r.status,"ms":round(dt,1),"content_length":hs.get("content-length"),
                "bytes_read":total,"sha256":hashlib.sha256(data).hexdigest(),
                "zero_bytes":data.count(b"\x00"),"body_text":data[:32].decode("latin1")}
    finally:
        conn.close()

# WS echo framing
def frame(op,payload):
    b=bytearray();b.append(0x80|op);n=len(payload)
    if n<126:b.append(0x80|n)
    elif n<65536:b.append(0x80|126);b+=struct.pack(">H",n)
    else:b.append(0x80|127);b+=struct.pack(">Q",n)
    k=os.urandom(4);b+=k;b+=bytes(c^k[i%4] for i,c in enumerate(payload));return bytes(b)
def rframe(s,timeout=5):
    s.settimeout(timeout)
    def rn(n):
        buf=b""
        while len(buf)<n:
            c=s.recv(n-len(buf))
            if not c: raise EOFError("eof")
            buf+=c
        return buf
    h=rn(2);op=h[0]&0x0f;m=bool(h[1]&0x80);ln=h[1]&0x7f
    if ln==126:ln=struct.unpack(">H",rn(2))[0]
    elif ln==127:ln=struct.unpack(">Q",rn(8))[0]
    k=rn(4) if m else b"";d=rn(ln) if ln else b""
    if m:d=bytes(c^k[i%4] for i,c in enumerate(d))
    return op, d
def ws():
    raw=socket.create_connection((IP,PORT),timeout=8)
    s=ctx().wrap_socket(raw,server_hostname=HOST);s.settimeout(8)
    key=base64.b64encode(os.urandom(16)).decode()
    s.sendall((f"GET /ws HTTP/1.1\r\nHost: {HOST}:{PORT}\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Key: {key}\r\nSec-WebSocket-Version: 13\r\nOrigin: https://www.speedtest.cn\r\n\r\n").encode())
    buf=b""
    while b"\r\n\r\n" not in buf: 
        c=s.recv(4096)
        if not c: break
        buf+=c
    return s

out={}
# 每类 <=5 轮、单次 <=64KB，符合本目录的低强度约束。
out["download_64k"]=[]
for i in range(5):
    r=http_req("GET", f"/download?size=65536&r={time.time()}", read_all_limit=65536)
    out["download_64k"].append(r)
    time.sleep(0.2)
out["upload_64k"]=[]
for i in range(5):
    r=http_req("POST", f"/upload?r={time.time()}", body=os.urandom(65536), read_all_limit=1024)
    out["upload_64k"].append(r)
    time.sleep(0.2)
# WS text ping 5 rounds, binary echo 64KB 1 round
s=ws()
out["ws_ping"]=[]
for i in range(5):
    p=f"PING {int(time.time()*1000)}".encode()
    t0=time.perf_counter(); s.sendall(frame(0x1,p)); op,d=rframe(s)
    out["ws_ping"].append({"opcode":op,"len":len(d),"echo_equal":d==p,"rtt_ms":round((time.perf_counter()-t0)*1000,2)})
payload=os.urandom(65536)
t0=time.perf_counter(); s.sendall(frame(0x2,payload)); op,d=rframe(s,10)
out["ws_binary_echo"]={"opcode":op,"sent_len":len(payload),"recv_len":len(d),"echo_equal":d==payload,
                        "sha256_sent":hashlib.sha256(payload).hexdigest(),"sha256_recv":hashlib.sha256(d).hexdigest(),
                        "rtt_ms":round((time.perf_counter()-t0)*1000,2)}
s.close()
print(json.dumps(out,ensure_ascii=False,indent=1))
