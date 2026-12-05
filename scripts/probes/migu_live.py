import os, sys, json, time, collections
import httpx
sys.stdout.reconfigure(encoding="utf-8", errors="replace")
os.environ["NO_PROXY"] = "localhost,127.0.0.1"
UA = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 Chrome/124 Safari/537.36"
h = {"User-Agent": UA, "Referer": "https://www.miguvideo.com/", "appId": "miguvideo", "terminalId": "www"}
c = httpx.Client(timeout=20, trust_env=True, follow_redirects=True, headers=h)
lst = c.get("https://v0-sc.miguvideo.com/vms-match/v6/staticcache/basic/match-list/normal-match-list/0/all/default/1/miguvideo").json()
items = []
for day, arr in ((lst.get("body") or {}).get("matchList") or {}).items():
    items += arr
print("total", len(items), collections.Counter(i.get("matchStatus") for i in items))
now_ms = int(time.time() * 1000)
live = [i for i in items if i.get("matchStatus") == "1"]
print("status=1 count", len(live))
for i in live[:3]:
    print(" cand", i.get("mgdbId"), i.get("pkInfoTitle"), i.get("matchStatus"))
for i in live[:3]:
    mid = i["mgdbId"]
    bd = c.get("https://vms-sc.miguvideo.com/vms-match/v6/staticcache/basic/basic-data/%s/miguvideo" % mid).json()
    b = bd.get("body") or {}
    pid = b.get("pId")
    print(mid, "pId", pid)
    if pid:
        r = c.get("https://webapi.miguvideo.com/gateway/playurl/v3/play/playurl", params={"contId": pid, "rateType": 3})
        j = r.json()
        print("  playurl", r.status_code, "code", j.get("code"))
