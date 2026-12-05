import json, os, re, sys
import httpx
sys.stdout.reconfigure(encoding="utf-8", errors="replace")
os.environ["NO_PROXY"] = "localhost,127.0.0.1"
UA = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 Chrome/124 Safari/537.36"
c = httpx.Client(timeout=15, trust_env=True, follow_redirects=True, headers={"User-Agent": UA, "Referer": "https://fanxing.kugou.com/"})
r = c.get("https://fx1.service.kugou.com/mfanxing-home/h5/cdn/room/index/list",
          params={"pid": 0, "kugouId": 0, "doubleLiveFirst": 1, "platform": 7, "version": 99999,
                  "channel": 0, "page": 1, "appid": 1010})
print("kugou list", r.status_code, len(r.text))
try:
    j = r.json()
    def find_rooms(o, path=""):
        out = []
        if isinstance(o, dict):
            if "roomId" in o or "roomid" in o:
                out.append((o.get("roomId") or o.get("roomid"), o.get("roomName") or o.get("nickName")))
            for k, v in o.items():
                out += find_rooms(v, path + "." + k)
        elif isinstance(o, list):
            for v in o[:3]:
                out += find_rooms(v, path)
        return out
    rooms = find_rooms(j)[:5]
    print("rooms", rooms)
    if rooms:
        rid = rooms[0][0]
        rr = c.get("https://fx1.service.kugou.com/video/mo/live/pull/h5/v3/streamaddr",
                   params={"roomId": rid, "platform": 18, "version": 1000, "streamType": "3-6",
                           "liveType": 1, "ch": "fx", "ua": "fx-mobile-h5", "kugouId": 0, "layout": 1})
        print("streamaddr", rr.status_code, len(rr.text), rr.text[:300].replace("\n", " "))
except Exception as e:
    print("ERR", type(e).__name__, e)
