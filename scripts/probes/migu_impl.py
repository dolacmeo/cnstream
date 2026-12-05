import os, re, sys, json, time
import httpx
sys.stdout.reconfigure(encoding="utf-8", errors="replace")
os.environ["NO_PROXY"] = "localhost,127.0.0.1"
UA = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 Chrome/124 Safari/537.36"
h = {"User-Agent": UA, "Referer": "https://www.miguvideo.com/", "appId": "miguvideo", "terminalId": "www",
     "clientId": "", "SDKCEId": "", "userId": "", "userToken": "", "X-UP-CLIENT-CHANNEL-ID": ""}
c = httpx.Client(timeout=20, trust_env=True, follow_redirects=True, headers=h)
lst = c.get("https://v0-sc.miguvideo.com/vms-match/v6/staticcache/basic/match-list/normal-match-list/0/all/default/1/miguvideo").json()
now = time.time()
cands = []
for day, items in ((lst.get("body") or {}).get("matchList") or {}).items():
    for it in items:
        st = it.get("startTime") or it.get("startTimeStr")
        cands.append(it)
print("matches", len(cands), "sample keys", list(cands[0].keys())[:12])
# 找 live 状态字段
for it in cands[:3]:
    print({k: it.get(k) for k in ("mgdbId", "pkInfoTitle", "startTime", "matchStatus", "status", "liveStatus")})
# 尝试第一个的 basic-data + playurl（带完整 header）
for it in cands[:3]:
    mid = it.get("mgdbId")
    bd = c.get("https://vms-sc.miguvideo.com/vms-match/v6/staticcache/basic/basic-data/%s/miguvideo" % mid).json()
    b = bd.get("body") or {}
    pid = b.get("pId")
    if not pid:
        continue
    for extra in ({}, {"contId": pid, "rateType": 3, "contentType": 1}):
        params = extra or {"contId": pid, "rateType": 3}
        r = c.get("https://webapi.miguvideo.com/gateway/playurl/v3/play/playurl", params=params)
        j = r.json()
        print(mid, "playurl", r.status_code, "code", j.get("code"), "bodylen", len(json.dumps(j.get("body") or {})))
        if (j.get("body") or {}).get("urlInfo"):
            ui = j["body"]["urlInfo"]
            print(" url", str(ui.get("url"))[:160])
            break
    break
