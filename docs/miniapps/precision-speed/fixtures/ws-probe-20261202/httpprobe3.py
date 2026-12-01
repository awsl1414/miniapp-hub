#!/usr/bin/env python3
"""只读头部探测 /download 的 size 上下界，不下载正文。"""
import json, ssl, http.client
HOST="node-103-27-27-20.speedtest.cn"; IP="103.27.27.20"; PORT=51090
UA="Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/537.36 Chrome/158.0.0.0 Safari/537.36"
def ctx():
    c=ssl.create_default_context(); c.check_hostname=False; c.verify_mode=ssl.CERT_NONE; return c
def head(size):
    conn=http.client.HTTPSConnection(IP,PORT,timeout=10,context=ctx()); conn.host=HOST
    try:
        conn.request("HEAD", f"/download?size={size}", headers={"Host":HOST,"User-Agent":UA})
        r=conn.getresponse(); r.read(1)
        return {"status":r.status,"content_length":r.getheader("content-length"),"content_type":r.getheader("content-type")}
    except Exception as e:
        return {"error":f"{type(e).__name__}: {e}"}
    finally: conn.close()
out={}
for s in (0,1,4096,5242880,10485759,10485760,10485761,16777216,67108864,104857600,268435456,536870912,1073741824,2147483648):
    out[str(s)]=head(s)
print(json.dumps(out,ensure_ascii=False,indent=1))
