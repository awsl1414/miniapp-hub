#!/usr/bin/env python3
"""只读补充：分块上传回执、HEAD /hello、OPTIONS 预检。"""
import json,os,socket,ssl,http.client
HOST="node-103-27-27-20.speedtest.cn";IP="103.27.27.20";PORT=51090
UA="Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/537.36 Chrome/158.0.0.0 Safari/537.36"
def ctx():
    c=ssl.create_default_context();c.check_hostname=False;c.verify_mode=ssl.CERT_NONE;return c
res={}
# chunked upload via raw HTTP/1.1
raw=socket.create_connection((IP,PORT),timeout=8);s=ctx().wrap_socket(raw,server_hostname=HOST)
body_a=os.urandom(1000);body_b=os.urandom(2000)
req=(f"POST /upload?r=0.5 HTTP/1.1\r\nHost: {HOST}:{PORT}\r\nUser-Agent: {UA}\r\n"
     "Content-Type: application/octet-stream\r\nTransfer-Encoding: chunked\r\nConnection: close\r\n\r\n")
s.sendall(req.encode())
s.sendall(f"{len(body_a):x}\r\n".encode()+body_a+b"\r\n")
s.sendall(f"{len(body_b):x}\r\n".encode()+body_b+b"\r\n")
s.sendall(b"0\r\n\r\n")
data=b""
while True:
    c=s.recv(4096)
    if not c: break
    data+=c
s.close()
head,_,body=data.partition(b"\r\n\r\n")
res["chunked_upload"]={"sent_payload":len(body_a)+len(body_b),"status_line":head.split(b"\r\n")[0].decode(),
                       "body":body[:80].decode("latin1")}
# HEAD /hello
conn=http.client.HTTPSConnection(IP,PORT,timeout=8,context=ctx());conn.host=HOST
conn.request("HEAD","/hello",headers={"Host":HOST,"User-Agent":UA})
r=conn.getresponse();r.read(1)
res["head_hello"]={"status":r.status,"cl":r.getheader("content-length"),"ct":r.getheader("content-type")}
conn.close()
# OPTIONS /upload
conn=http.client.HTTPSConnection(IP,PORT,timeout=8,context=ctx());conn.host=HOST
conn.request("OPTIONS","/upload",headers={"Host":HOST,"User-Agent":UA,"Origin":"https://www.speedtest.cn","Access-Control-Request-Method":"POST"})
r=conn.getresponse();b=r.read(200)
res["options_upload"]={"status":r.status,"headers":{k.lower():v for k,v in r.getheaders()},"body":b[:100].decode("latin1")}
conn.close()
print(json.dumps(res,ensure_ascii=False,indent=1))
