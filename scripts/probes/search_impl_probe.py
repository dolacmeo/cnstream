import hashlib, json, os, re, sys, time
import httpx
from urllib.parse import urlencode
sys.stdout.reconfigure(encoding="utf-8", errors="replace")
os.environ["NO_PROXY"] = "localhost,127.0.0.1"
UA = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 Chrome/124 Safari/537.36"
c = httpx.Client(timeout=15, trust_env=True, follow_redirects=True, headers={"User-Agent": UA})
MIXIN = [46,47,18,2,53,8,23,32,15,50,10,31,58,3,45,35,27,43,5,49,33,9,42,19,29,28,14,39,12,38,41,13,37,48,7,16,24,55,40,61,26,17,0,1,60,51,30,4,22,25,54,21,56,59,6,63,57,62,11,36,20,34,44,52]
def keys():
    j = c.get("https://api.bilibili.com/x/web-interface/nav").json()
    w = (j.get("data") or {}).get("wbi_img") or {}
    img = w.get("img_url", "").rsplit("/", 1)[-1].split(".")[0]
    sub = w.get("sub_url", "").rsplit("/", 1)[-1].split(".")[0]
    return "".join((img + sub)[i] for i in MIXIN)[:32]
def sign(p, mixin):
    p = dict(p); p["wts"] = int(time.time())
    q = "&".join("%s=%s" % (k, str(v).replace("!", "").replace("'", "").replace("(", "").replace(")", "").replace("*", "")) for k, v in sorted(p.items()))
    p["w_rid"] = hashlib.md5((q + mixin).encode()).hexdigest()
    return p
mixin = keys()
r = c.get("https://api.bilibili.com/x/web-interface/wbi/search/type",
          params=sign({"search_type": "live", "keyword": "游戏", "page": 1, "page_size": 20}, mixin),
          headers={"Referer": "https://search.bilibili.com/"})
j = r.json()
data = j.get("data") or {}
print("code", j.get("code"), "data keys", list(data.keys())[:8])
res = data.get("result") or []
print("result type", type(res).__name__, "len", len(res) if hasattr(res, "__len__") else "-")
if isinstance(res, list) and res:
    print("sample", [(x.get("roomid"), (x.get("title") or "")[:16]) for x in res[:3]])
elif isinstance(res, dict):
    for k, v in list(res.items())[:4]:
        print(" key", k, type(v).__name__, (len(v) if hasattr(v, "__len__") else ""))
# 咪咕实现
r2 = httpx.get("https://raw.githubusercontent.com/wbt5/real-url/master/migu.py", timeout=25)
print("\n===== migu.py =====")
print(r2.text[:2000])
