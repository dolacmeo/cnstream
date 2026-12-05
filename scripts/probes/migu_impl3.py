import os, sys, json
import httpx
sys.stdout.reconfigure(encoding="utf-8", errors="replace")
os.environ["NO_PROXY"] = "localhost,127.0.0.1"
UA = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 Chrome/124 Safari/537.36"
h = {"User-Agent": UA, "Referer": "https://www.miguvideo.com/", "appId": "miguvideo", "terminalId": "www",
     "X-UP-CLIENT-CHANNEL-ID": "miguvideo"}
c = httpx.Client(timeout=20, trust_env=True, follow_redirects=True, headers=h)
pid = "969810406"
attempts = [
 ("GET v3 rate3 + channel", "GET", "https://webapi.miguvideo.com/gateway/playurl/v3/play/playurl", {"contId": pid, "rateType": 3, "channelId": "miguvideo"}),
 ("GET v3 contentType", "GET", "https://webapi.miguvideo.com/gateway/playurl/v3/play/playurl", {"contId": pid, "rateType": 3, "contentType": "1", "startTime": ""}),
 ("POST v3 json", "POST", "https://webapi.miguvideo.com/gateway/playurl/v3/play/playurl", None),
 ("GET v4", "GET", "https://webapi.miguvideo.com/gateway/playurl/v4/play/playurl", {"contId": pid, "rateType": 3}),
 ("GET app v3", "GET", "https://app-sc.miguvideo.com/vms-match/v6/playurl/969810406", None),
]
for name, m, u, params in attempts:
    try:
        if m == "POST":
            r = c.post(u, json={"contId": pid, "rateType": 3})
        else:
            r = c.get(u, params=params or {})
        try:
            j = r.json()
            print("%-22s %s code=%s body=%s" % (name, r.status_code, j.get("code"), str(j.get("body"))[:70]))
        except Exception:
            print("%-22s %s %s" % (name, r.status_code, r.text[:70]))
    except Exception as e:
        print("%-22s ERR %s" % (name, type(e).__name__))
