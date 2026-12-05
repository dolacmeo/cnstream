import os, re, sys, json
import httpx
sys.stdout.reconfigure(encoding="utf-8", errors="replace")
os.environ["NO_PROXY"] = "localhost,127.0.0.1"
c = httpx.Client(timeout=25, trust_env=True, follow_redirects=True, headers={"User-Agent": "Mozilla/5.0"})
# 1) 下载 douyin ab_sign
r = c.get("https://raw.githubusercontent.com/ihmily/streamget/main/streamget/platforms/douyin/ab_sign.py")
print("ab_sign", r.status_code, len(r.text))
if r.status_code == 200:
    open(r"C:\Projects\cnstream\scripts\ab_sign.py", "w", encoding="utf-8").write(r.text)
    print("\n".join([l for l in r.text.splitlines() if l.strip()][:25])[:900])
# 2) 虎牙搜索变体
UA = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 Chrome/124 Safari/537.36"
c2 = httpx.Client(timeout=12, trust_env=True, follow_redirects=True, headers={"User-Agent": UA, "Referer": "https://www.huya.com/"})
for name, u, params in [
 ("huya-cb", "https://www.huya.com/cache1min.php", {"m": "Search", "do": "search", "k": "游戏", "v": 2, "callback": "searchData"}),
 ("huya-m", "https://m.huya.com/search", {"k": "游戏"}),
 ("huya-suggest", "https://www.huya.com/cache1min.php", {"m": "Search", "do": "getSuggest", "k": "游戏"}),
]:
    try:
        rr = c2.get(u, params=params)
        t = rr.text
        ids = re.findall(r'"(?:roomid|rid|profileRoom)"\s*:\s*"?(\d{4,12})', t)
        print(name, rr.status_code, len(t), "ids", len(set(ids)), t[:70].replace("\n", " "))
    except Exception as e:
        print(name, "ERR", type(e).__name__)
