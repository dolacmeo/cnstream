import os, sys, httpx
sys.stdout.reconfigure(encoding="utf-8", errors="replace")
os.environ["NO_PROXY"] = "localhost,127.0.0.1"
UA = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 Chrome/124 Safari/537.36"
c = httpx.Client(timeout=12, trust_env=True, follow_redirects=True, headers={"User-Agent": UA, "Referer": "https://www.huya.com/"})
r = c.get("https://mp.huya.com/cache.php", params={"m": "Live", "do": "profileRoom", "roomid": 257085},
          headers={"Referer": "https://m.huya.com/"})
b = (((r.json().get("data") or {}).get("stream") or {}).get("baseSteamInfoList") or [])[0]
u = "%s/%s.flv?%s" % (b["sFlvUrl"].rstrip("/"), b["sStreamName"], b["sFlvAntiCode"])
for i in range(3):
    try:
        with c.stream("GET", u) as rr:
            buf = b""
            for p in rr.iter_bytes(1024):
                buf += p
                if len(buf) >= 1024: break
        print(i, rr.status_code, buf[:8])
    except Exception as e:
        print(i, "ERR", type(e).__name__)
