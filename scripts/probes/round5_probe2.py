import os, sys
import httpx
sys.stdout.reconfigure(encoding="utf-8", errors="replace")
os.environ["NO_PROXY"] = "localhost,127.0.0.1"
UA = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 Chrome/124 Safari/537.36"
c = httpx.Client(timeout=12, trust_env=True, follow_redirects=True, headers={"User-Agent": UA})
tests = [
 ("hj-hot", "https://api.huajiao.com/live/hot", {"page": 1}, "https://www.huajiao.com/"),
 ("hj-rec", "https://api.huajiao.com/live/recommend", {}, "https://www.huajiao.com/"),
 ("hj-h5", "https://h.huajiao.com/hot", {}, "https://h.huajiao.com/"),
 ("hj-papi", "https://papi.huajiao.com/live/list", {"page": 1}, "https://www.huajiao.com/"),
]
for name, url, p, ref in tests:
    try:
        r = c.get(url, params=p, headers={"Referer": ref})
        print("%-10s %3d %6d %s" % (name, r.status_code, len(r.text), r.text[:80].replace("\n", " ")))
    except Exception as e:
        print("%-10s ERR %s" % (name, type(e).__name__))
