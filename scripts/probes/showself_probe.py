import os, re, sys, json
import httpx
sys.stdout.reconfigure(encoding="utf-8", errors="replace")
os.environ["NO_PROXY"] = "localhost,127.0.0.1"
UA = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 Chrome/124 Safari/537.36"
c = httpx.Client(timeout=15, trust_env=True, follow_redirects=True, headers={"User-Agent": UA, "Referer": "https://www.showself.com/"})
for name in ("CommonRooms", "tagRoom", "pktagrooms", "rank"):
    try:
        r = c.get("https://www.showself.com/json/%s.json" % name)
        t = r.text
        ids = list(dict.fromkeys(re.findall(r'"(?:roomid|roomId|rid)"\s*:\s*"?(\d{3,12})', t)))[:5]
        print("%-12s %3d %8d ids=%s" % (name, r.status_code, len(t), ids))
    except Exception as e:
        print(name, "ERR", type(e).__name__)
