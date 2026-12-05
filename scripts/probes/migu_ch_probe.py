import os, re, sys
import httpx
from urllib.parse import urlsplit
sys.stdout.reconfigure(encoding="utf-8", errors="replace")
os.environ["NO_PROXY"] = "localhost,127.0.0.1"
UA = "okhttp/3.12.0"
SRC = "gslbserv.itv.cmvideo.cn"
CDN = "cache.ott.fifalive.itv.cmvideo.cn"
cid = "3000000020000011525"
# 1) 取 302
u = "http://%s/index.m3u8?channel-id=FifastbLive&Contentid=%s&livemode=1&stbId=cnstream" % (SRC, cid)
r = httpx.get(u, headers={"User-Agent": UA}, timeout=15, follow_redirects=False, trust_env=True)
print("src", r.status_code, "location:", (r.headers.get("location") or "")[:160])
loc = r.headers.get("location") or ""
if loc:
    p = urlsplit(loc)
    print("dead host:", p.netloc, "path:", p.path[:60])
    new = "http://%s%s%s" % (CDN, p.path, ("?" + p.query) if p.query else "")
    r2 = httpx.get(new, headers={"User-Agent": UA}, timeout=15, follow_redirects=True, trust_env=True)
    print("cdn", r2.status_code, "is_m3u8", "#EXTM3U" in r2.text)
    print(r2.text[:160].replace("\n", " | "))
