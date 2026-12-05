import json, os, sys
import httpx
sys.stdout.reconfigure(encoding="utf-8", errors="replace")
os.environ["NO_PROXY"] = "localhost,127.0.0.1"
d = json.load(open(r"C:\Projects\cnstream\catalog\live-streams.json", encoding="utf-8"))
c = httpx.Client(timeout=15, trust_env=True, follow_redirects=True, headers={"User-Agent": "Mozilla/5.0", "Referer": "https://www.bilibili.com/"})
seen = set()
for s in d["streams"]:
    p = s["site_id"]
    if p in seen: continue
    seen.add(p)
    try:
        r = c.get(s["url"], headers={"Range": "bytes=0-512"})
        head = r.content[:40]
        ok = b"#EXTM3U" in r.content or head[:3] == b"FLV"
        print("%-14s %3s %6d  %-22s %s" % (p, r.status_code, len(r.content), s["protocol"], ("OK" if ok else head[:20])))
    except Exception as e:
        print("%-14s ERR %s" % (p, type(e).__name__))
