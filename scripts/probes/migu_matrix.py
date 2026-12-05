import os, sys, time, uuid
import httpx
sys.stdout.reconfigure(encoding="utf-8", errors="replace")
os.environ["NO_PROXY"] = "localhost,127.0.0.1"
UA = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 Chrome/121.0.0.0 Safari/537.36"
h = {"User-Agent": UA, "referer": "https://www.miguvideo.com/", "origin": "https://www.miguvideo.com",
     "appCode": "miguvideo_default_www", "appId": "miguvideo", "channel": "H5"}
c = httpx.Client(timeout=20, trust_env=True, follow_redirects=True, headers=h)
mid = "120000603278"
pid = "969970405"
tests = [
 ("rateType-list", "https://webapi.miguvideo.com/gateway/playurl/v3/play/playurl", {"contId": pid, "rateType": "1,2,3,4"}),
 ("rateType-1", "https://webapi.miguvideo.com/gateway/playurl/v3/play/playurl", {"contId": pid, "rateType": "1"}),
 ("worldcup-view", "https://app-sc.miguvideo.com/vms-worldcup/v3/basic-data/all-view-list/%s/2/3000060800" % mid, None),
]
for name, u, params in tests:
    try:
        r = c.get(u, params=params) if params else c.get(u)
        j = r.json() if r.text.startswith("{") else {}
        print("%-14s %s code=%s" % (name, r.status_code, j.get("code")))
        if name == "worldcup-view":
            b = j.get("body") or {}
            print("  keys", list(b.keys())[:8])
            import re
            urls = re.findall(r'https?://[^"\']+\.(?:m3u8|flv|mp4)[^"\']*', r.text)[:3]
            print("  urls", [u[:110] for u in urls])
        else:
            print("  info", str(j.get("info"))[:80], "body", str(j.get("body"))[:80])
    except Exception as e:
        print("%-14s ERR %s" % (name, type(e).__name__))
