import hashlib, os, re, sys, time, json
import httpx
sys.stdout.reconfigure(encoding="utf-8", errors="replace")
os.environ["NO_PROXY"] = "localhost,127.0.0.1"
UA = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 Chrome/124 Safari/537.36"
c = httpx.Client(timeout=12, trust_env=True, follow_redirects=True, headers={"User-Agent": UA})

src = httpx.get("https://raw.githubusercontent.com/soimort/you-get/develop/src/you_get/extractors/mgtv.py",
                timeout=25, follow_redirects=True, trust_env=True).text
for line in src.splitlines():
    if "pcweb" in line or "api.mgtv" in line or "mgtv.com/" in line:
        print("mgtv.py:", line.strip()[:150])

# B站 wbi 视频搜索
MIXIN = [46,47,18,2,53,8,23,32,15,50,10,31,58,3,45,35,27,43,5,49,33,9,42,19,29,28,14,39,12,38,41,13,37,48,7,16,24,55,40,61,26,17,0,1,60,51,30,4,22,25,54,21,56,59,6,63,57,62,11,36,20,34,44,52]
nav = c.get("https://api.bilibili.com/x/web-interface/nav").json()
w = (nav.get("data") or {}).get("wbi_img") or {}
img = w.get("img_url", "").rsplit("/",1)[-1].split(".")[0]
sub = w.get("sub_url", "").rsplit("/",1)[-1].split(".")[0]
mixin = "".join((img+sub)[i] for i in MIXIN)[:32]
p = {"search_type": "video", "keyword": "电影", "page": 1}
p["wts"] = int(time.time())
q = "&".join("%s=%s" % (k, str(v).replace("!","").replace("'","").replace("(","").replace(")","").replace("*","")) for k, v in sorted(p.items()))
p["w_rid"] = hashlib.md5((q + mixin).encode()).hexdigest()
r = c.get("https://api.bilibili.com/x/web-interface/wbi/search/type", params=p,
          headers={"Referer": "https://search.bilibili.com/"})
j = r.json()
res = (j.get("data") or {}).get("result") or []
print("\nbili video search code=%s results=%d" % (j.get("code"), len(res) if isinstance(res, list) else 0))
if isinstance(res, list) and res:
    print("  第一条:", {k: str(res[0].get(k))[:36] for k in ("bvid","title","author","play","pubdate")})
