import os, re, sys
import httpx
sys.stdout.reconfigure(encoding="utf-8", errors="replace")
os.environ["NO_PROXY"] = "localhost,127.0.0.1"
UA = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 Chrome/124 Safari/537.36"
c = httpx.Client(timeout=15, trust_env=True, follow_redirects=True, headers={"User-Agent": UA})
r = c.get("https://www.huajiao.com/l/346916204")
print("page", r.status_code, len(r.text))
ids = list(dict.fromkeys(re.findall(r'huajiao\.com/l/(\d{5,14})', r.text)))
print("liveids on page", ids[:10], "count", len(ids))
# getFeedInfo
ts = str(int(__import__("time").time()))
g = c.get("https://h.huajiao.com/api/getFeedInfo", params={"sid": ts, "liveid": "346916204"},
          headers={"Referer": "https://h.huajiao.com/l/index?liveid=346916204&qd=hu"})
print("\nfeedinfo", g.status_code, len(g.text), g.text[:200].replace("\n", " "))
try:
    j = g.json()
    d = j.get("data") or {}
    print("keys", list(d.keys())[:8], "live keys", list((d.get("live") or {}).keys())[:8])
    print("main", str((d.get("live") or {}).get("main"))[:150])
except Exception as e:
    print("ERR", type(e).__name__)
