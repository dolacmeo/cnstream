import os, re, sys
import httpx
sys.stdout.reconfigure(encoding="utf-8", errors="replace")
os.environ["NO_PROXY"] = "localhost,127.0.0.1"
UA = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 Chrome/124 Safari/537.36"
c = httpx.Client(timeout=15, trust_env=True, follow_redirects=True, headers={"User-Agent": UA})
for name, u in [("hot", "https://www.huajiao.com/hot"), ("live", "https://www.huajiao.com/live"),
                ("rank", "https://www.huajiao.com/rank")]:
    try:
        r = c.get(u)
        ids = list(dict.fromkeys(re.findall(r'huajiao\.com/l/(\d{5,14})', r.text)))[:5]
        print(name, r.status_code, len(r.text), "ids", ids, r.url)
    except Exception as e:
        print(name, "ERR", type(e).__name__)
# 咪咕开源实现里的列表接口
r = c.get("https://raw.githubusercontent.com/develop202/migu_video/main/utils/updateData.js")
print("\nmigu updateData", r.status_code, len(r.text))
for line in r.text.splitlines():
    if any(k in line for k in ("http", "mgdbId", "contId", "match", "list")):
        print("  ", line.strip()[:140])
