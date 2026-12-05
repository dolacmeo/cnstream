import os, sys
sys.path.insert(0, r"C:\Projects\cnstream\scripts")
import httpx
sys.stdout.reconfigure(encoding="utf-8", errors="replace")
os.environ["NO_PROXY"] = "localhost,127.0.0.1"
UA = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 Chrome/124 Safari/537.36"
c = httpx.Client(timeout=12, trust_env=True, follow_redirects=True, headers={"User-Agent": UA, "Referer": "https://m.huya.com/"})
for rid in ("660000", "880351"):
    r = c.get("https://mp.huya.com/cache.php", params={"m": "Live", "do": "profileRoom", "roomid": rid})
    b = (((r.json().get("data") or {}).get("stream") or {}).get("baseSteamInfoList") or [{}])[0]
    u = "%s/%s.flv?%s" % (str(b.get("sFlvUrl", "")).rstrip("/"), b.get("sStreamName"), b.get("sFlvAntiCode"))
    try:
        with c.stream("GET", u, headers={"Referer": "https://www.huya.com/", "User-Agent": UA}) as rr:
            buf = b""
            for p in rr.iter_bytes(1024):
                buf += p
                if len(buf) >= 1024: break
        print(rid, rr.status_code, buf[:8], u[:80])
    except Exception as e:
        print(rid, "ERR", type(e).__name__)
