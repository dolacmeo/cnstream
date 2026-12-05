import os, re, sys
import httpx
sys.stdout.reconfigure(encoding="utf-8", errors="replace")
os.environ["NO_PROXY"] = "localhost,127.0.0.1"
UA = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 Chrome/124 Safari/537.36"
c = httpx.Client(timeout=15, trust_env=True, follow_redirects=True, headers={"User-Agent": UA})
for name, u in [("showself", "https://www.showself.com/"), ("momo", "https://live.immomo.com/"),
                ("6cn", "https://v.6.cn/"), ("pptv", "https://sports.pptv.com/sportslive")]:
    try:
        r = c.get(u)
        t = r.text
        hits = {}
        for pat in (r'"roomid"\s*:\s*"?(\d{3,12})', r'roomid=(\d{3,12})', r'"rid"\s*:\s*"?(\d{3,12})',
                    r'sectionid=(\d{4,12})', r'"sectionId"\s*:\s*"?(\d{4,12})', r'/room/(\d{3,12})',
                    r'"liveId"\s*:\s*"?(\d{3,14})', r'"liveid"\s*:\s*"?(\d{3,14})'):
            m = re.findall(pat, t)[:3]
            if m:
                hits[pat] = m
        print(name, r.status_code, len(t), hits)
    except Exception as e:
        print(name, "ERR", type(e).__name__)
