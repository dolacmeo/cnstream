import os, sys, json
import httpx
sys.stdout.reconfigure(encoding="utf-8", errors="replace")
os.environ["NO_PROXY"] = "localhost,127.0.0.1"
UA = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 Chrome/124 Safari/537.36"
c = httpx.Client(timeout=20, trust_env=True, follow_redirects=True, headers={"User-Agent": UA, "Referer": "https://www.laifeng.com/"})
info = json.dumps({"clientInfo": {"appName": "laifengPc", "appVersion": "1.0.0", "appKey": "24679788", "appId": 1000}})
r = c.get("https://yapi.laifeng.com/lftop/mtop.youku.laifeng.rec.pc.attention.get/2.0/",
          params={"page": 1, "pageSize": 6, "filter": 5, "appKey": "24679788", "info": info})
items = ((r.json().get("data") or {}).get("itemList") or [])
room = next((i["roomId"] for i in items if i.get("isLiving") and i.get("roomId")), None)
print("room", room)
rr = c.get("https://yapi.laifeng.com/lftop/mtop.youku.laifeng.live.center.liveplaycontrol/1.0/",
           params={"liveId": room, "ccode": "live05010101laifeng", "app": "Pc", "appKey": "24679788", "info": info}).json()
data = (rr.get("data") or {}).get("data") or {}
print("data keys", list(data.keys()))
def walk(o, path=""):
    if isinstance(o, dict):
        for k, v in o.items():
            walk(v, path + "." + k)
    elif isinstance(o, list):
        for i, v in enumerate(o[:5]):
            walk(v, path + "[%d]" % i)
    elif isinstance(o, str):
        if any(x in o.lower() for x in ("http", "m3u8", "flv", "artc", "rtmp", "ws://", "wss://")) and len(o) < 400:
            print("URL", path, "=", o[:200])
walk(data)
