import os, re, sys
import httpx
sys.stdout.reconfigure(encoding="utf-8", errors="replace")
os.environ["NO_PROXY"] = "localhost,127.0.0.1"
UA = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 Chrome/124 Safari/537.36"
c = httpx.Client(timeout=12, trust_env=True, follow_redirects=True, headers={"User-Agent": UA})
page = c.get("https://v.6.cn/").text
rids = list(dict.fromkeys(re.findall(r'"rid"\s*:\s*"?(\d{3,12})', page)))[:8]
print("rids", rids)
for rid in rids:
    try:
        h = c.get("https://v.6.cn/%s" % rid).text
        m = re.findall(r'"flvtitle":"v(\d*?)-(\d*?)"', h)
        islive = re.findall(r'"(?:live|is_live|live_status)"\s*:\s*"?(\d)"?', h)[:3]
        print(rid, "flv", m[:1], "live flags", islive)
    except Exception as e:
        print(rid, "ERR", type(e).__name__)
