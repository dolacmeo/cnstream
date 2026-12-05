import os, re, sys, json
import httpx
sys.stdout.reconfigure(encoding="utf-8", errors="replace")
os.environ["NO_PROXY"] = "localhost,127.0.0.1"
UA = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 Chrome/124 Safari/537.36"
c = httpx.Client(timeout=15, trust_env=True, follow_redirects=True, headers={"User-Agent": UA, "Referer": "https://cc.163.com/"})
# CC 列表
try:
    r = c.get("https://cc.163.com/api/category/live/", params={"format": "json", "start": 0, "size": 30})
    j = r.json()
    lives = j.get("lives") or []
    print("cc list", r.status_code, len(r.text), "lives", len(lives), "keys", list(lives[0].keys())[:12] if lives else None)
    if lives:
        print("sample", {k: lives[0].get(k) for k in ("ccid", "id", "title", "nickname")})
except Exception as e:
    print("cc ERR", type(e).__name__, e)
# YY 搜索 t=120
try:
    r = c.get("https://www.yy.com/apiSearch/doSearch.json", params={"q": "热门", "t": 120, "n": 1, "s": 0},
              headers={"Referer": "https://www.yy.com/search?target=热门&type=120"})
    j = r.json()
    print("\nyy search", r.status_code, json.dumps(j, ensure_ascii=False)[:600])
except Exception as e:
    print("yy ERR", type(e).__name__)
# 映客 uid+live_id
try:
    r = c.get("https://webapi.busi.inke.cn/web/Live_hot_pc", params={"page": 1, "count": 10},
              headers={"Referer": "https://www.inke.cn/", "Origin": "https://www.inke.cn"})
    j = r.json()
    rec = ((j.get("data") or {}).get("list") or {}).get("recommend") or []
    print("\ninke rec", len(rec), "keys", list(rec[0].keys())[:10] if rec else None)
    if rec:
        print("sample", {k: rec[0].get(k) for k in ("uid", "live_id", "nick")})
except Exception as e:
    print("inke ERR", type(e).__name__)
