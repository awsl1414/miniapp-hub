#!/usr/bin/env python3
"""区分回执来自 Content-Length 还是实际已收字节：声明 1000 只发 500，不半关，等 4 秒。"""
import json,socket,ssl,time
HOST="node-103-27-27-20.speedtest.cn";IP="103.27.27.20";PORT=51090
def ctx():
    c=ssl.create_default_context();c.check_hostname=False;c.verify_mode=ssl.CERT_NONE;return c
def run(declared,sent):
    r=socket.create_connection((IP,PORT),timeout=8);s=ctx().wrap_socket(r,server_hostname=HOST);s.settimeout(4)
    s.sendall(f"POST /upload?r=9 HTTP/1.1\r\nHost: {HOST}:{PORT}\r\nContent-Type: application/octet-stream\r\nContent-Length: {declared}\r\nConnection: close\r\n\r\n".encode()+b"D"*sent)
    t0=time.monotonic()
    try:
        data=s.recv(4096)
    except socket.timeout:
        data=b""
    dt=round(time.monotonic()-t0,2)
    s.close()
    return {"declared":declared,"sent":sent,"waited_s":dt,"recv":data[:120].decode("latin1")}
print(json.dumps([run(1000,500),run(500,500),run(1000,1000)],ensure_ascii=False,indent=1))
