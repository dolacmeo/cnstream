import os, sys, json
import httpx
sys.stdout.reconfigure(encoding="utf-8", errors="replace")
os.environ["NO_PROXY"] = "localhost,127.0.0.1"
UA = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 Chrome/124 Safari/537.36"
c = httpx.Client(timeout=15, trust_env=True, follow_redirects=True, headers={"User-Agent": UA})
j = c.get("https://www.douyu.com/japi/search/api/getSearchRec", params={"kw": "游戏"},
          headers={"Referer": "https://www.douyu.com/"}).json()
for it in (j.get("data") or {}).get("roomResult") or []:
    print({k: it.get(k) for k in ("rid", "roomId", "nickName", "cid", "isLive", "roomName", "url") if k in it})
    print("  all keys:", list(it.keys())[:20])
    break
