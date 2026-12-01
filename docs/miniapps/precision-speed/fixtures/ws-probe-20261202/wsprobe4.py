#!/usr/bin/env python3
"""补充：TLS 证书校验、Range 语义、multipart 回执、非法 opcode。"""
import base64,json,os,socket,ssl,struct,time,http.client
HOST="node-103-27-27-20.speedtest.cn";IP="103.27.27.20";PORT=51090
UA="Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/537.36 Chrome/158.0.0.0 Safari/537.36"
def ctx_verify():
    return ssl.create_default_context()
def ctx_none():
    c=ssl.create_default_context();c.check_hostname=False;c.verify_mode=ssl.CERT_NONE;return c
res={}
# 1 TLS full verification
try:
    raw=socket.create_connection((IP,PORT),timeout=8)
    s=ctx_verify().wrap_socket(raw,server_hostname=HOST)
    cert=s.getpeercert()
    res["tls_verified"]={"ok":True,"version":s.version(),"cipher":s.cipher()[0],
        "subject":str(cert.get("subject")),"issuer":str(cert.get("issuer")),
        "notAfter":cert.get("notAfter"),"san":cert.get("subjectAltName")}
    s.close()
except Exception as e:
    res["tls_verified"]={"ok":False,"error":f"{type(e).__name__}: {e}"}
# 2 Range on /download
def get(path,headers=None,read=70000):
    conn=http.client.HTTPSConnection(IP,PORT,timeout=10,context=ctx_none());conn.host=HOST
    h={"Host":HOST,"User-Agent":UA};h.update(headers or {})
    try:
        conn.request("GET",path,headers=h)
        r=conn.getresponse();d=r.read(read)
        return {"status":r.status,"headers":{k.lower():v for k,v in r.getheaders()},"bytes":len(d)}
    finally:conn.close()
res["range_0_65535"]=get("/download?size=10485760",{"Range":"bytes=0-65535"},70000)
res["range_0_1023"]=get("/download?size=10485760",{"Range":"bytes=0-1023"},4096)
# 3 multipart receipt
boundary="----t5boundary"
part1=("--"+boundary+"\r\nContent-Disposition: form-data; name=\"file\"; filename=\"a.bin\"\r\nContent-Type: application/octet-stream\r\n\r\n").encode()
body=part1+os.urandom(1000)+("\r\n--"+boundary+"--\r\n").encode()
conn=http.client.HTTPSConnection(IP,PORT,timeout=10,context=ctx_none());conn.host=HOST
conn.request("POST","/upload?r=0.1",body=body,headers={"Host":HOST,"User-Agent":UA,"Content-Type":f"multipart/form-data; boundary={boundary}"})
r=conn.getresponse();txt=r.read(200).decode("latin1");res["multipart_upload"]={"sent_body_bytes":len(body),"status":r.status,"body":txt}
conn.close()
# 4 invalid opcode on WS
def frame(op,payload):
    b=bytearray();b.append(0x80|op);n=len(payload)
    if n<126:b.append(0x80|n)
    else:b.append(0x80|126);b+=struct.pack(">H",n)
    k=os.urandom(4);b+=k;b+=bytes(c^k[i%4] for i,c in enumerate(payload));return bytes(b)
def rframe(s,timeout=4):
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
raw=socket.create_connection((IP,PORT),timeout=8);s=ctx_none().wrap_socket(raw,server_hostname=HOST)
key=base64.b64encode(os.urandom(16)).decode()
s.sendall((f"GET /ws HTTP/1.1\r\nHost: {HOST}:{PORT}\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Key: {key}\r\nSec-WebSocket-Version: 13\r\n\r\n").encode())
buf=b""
while b"\r\n\r\n" not in buf: buf+=s.recv(4096)
try:
    s.sendall(frame(0x3,b"x"))
    op,d=rframe(s);res["invalid_opcode"]={"opcode":op,"len":len(d),"data_hex":d.hex(),"text":d.decode("latin1")}
except Exception as e:
    res["invalid_opcode"]={"err":f"{type(e).__name__}: {e}"}
s.close()
print(json.dumps(res,ensure_ascii=False,indent=1))
