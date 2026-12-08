#!/usr/bin/env python3
"""只观测：/upload 回执是否等于声明的 Content-Length，而非实际到达字节。"""
import json,os,socket,ssl,time
HOST="node-103-27-27-20.speedtest.cn";IP="103.27.27.20";PORT=51090
def ctx():
    c=ssl.create_default_context();c.check_hostname=False;c.verify_mode=ssl.CERT_NONE;return c
def raw_conn():
    r=socket.create_connection((IP,PORT),timeout=8)
    s=ctx().wrap_socket(r,server_hostname=HOST);s.settimeout(6);return s
def read_resp(s):
    data=b""
    while True:
        try: c=s.recv(4096)
        except socket.timeout: break
        if not c: break
        data+=c
        if b"\r\n\r\n" in data:
            head,_,rest=data.partition(b"\r\n\r\n")
            cl=None
            for ln in head.split(b"\r\n"):
                if ln.lower().startswith(b"content-length:"): cl=int(ln.split(b":")[1])
            if cl is not None and len(rest)>=cl: break
    head,_,body=data.partition(b"\r\n\r\n")
    return head.decode("latin1"),body
out={}
# 1 declared 1000, send 500 then half-close
s=raw_conn()
s.sendall(f"POST /upload?r=1 HTTP/1.1\r\nHost: {HOST}:{PORT}\r\nContent-Type: application/octet-stream\r\nContent-Length: 1000\r\nConnection: close\r\n\r\n".encode()+b"A"*500)
try: s.shutdown(socket.SHUT_WR)
except Exception: pass
head,body=read_resp(s)
out["declared_1000_sent_500"]={"status":head.split("\r\n")[0],"body":body[:64].decode("latin1")}
s.close()
# 2 declared 500, send 1000 (extra bytes)
s=raw_conn()
s.sendall(f"POST /upload?r=2 HTTP/1.1\r\nHost: {HOST}:{PORT}\r\nContent-Type: application/octet-stream\r\nContent-Length: 500\r\nConnection: close\r\n\r\n".encode()+b"B"*1000)
head,body=read_resp(s)
out["declared_500_sent_1000"]={"status":head.split("\r\n")[0],"body":body[:64].decode("latin1")}
s.close()
# 3 declared 0 with body
s=raw_conn()
s.sendall(f"POST /upload?r=3 HTTP/1.1\r\nHost: {HOST}:{PORT}\r\nContent-Type: application/octet-stream\r\nContent-Length: 0\r\nConnection: close\r\n\r\n".encode()+b"C"*100)
head,body=read_resp(s)
out["declared_0_sent_100"]={"status":head.split("\r\n")[0],"body":body[:64].decode("latin1")}
s.close()
print(json.dumps(out,ensure_ascii=False,indent=1))
