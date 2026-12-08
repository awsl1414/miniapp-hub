#!/usr/bin/env python3
"""只读 HEAD：/download 的 size 归一化边界。"""
import json,ssl,http.client
HOST="node-103-27-27-20.speedtest.cn";IP="103.27.27.20";PORT=51090
UA="Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/537.36 Chrome/158.0.0.0 Safari/537.36"
def ctx():
    c=ssl.create_default_context();c.check_hostname=False;c.verify_mode=ssl.CERT_NONE;return c
def head(path):
    conn=http.client.HTTPSConnection(IP,PORT,timeout=10,context=ctx());conn.host=HOST
    try:
        conn.request("HEAD",path,headers={"Host":HOST,"User-Agent":UA})
        r=conn.getresponse();r.read(1)
        return {"status":r.status,"cl":r.getheader("content-length"),"ct":r.getheader("content-type")}
    except Exception as e:return {"err":f"{type(e).__name__}: {e}"}
    finally:conn.close()
out={}
for s in ["0","1","1024","1048575","1048576","1048577","5242880","10485759","10485760","10485761","4294967295","4294967296","999999999999999999999","1.5","1e8",""]:
    out[s or "(empty)"]=head(f"/download?size={s}")
print(json.dumps(out,ensure_ascii=False,indent=1))
