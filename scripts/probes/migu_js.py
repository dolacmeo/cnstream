import os, re, sys
import httpx
sys.stdout.reconfigure(encoding="utf-8", errors="replace")
os.environ["NO_PROXY"] = "localhost,127.0.0.1"
UA = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 Chrome/124 Safari/537.36"
c = httpx.Client(timeout=25, trust_env=True, follow_redirects=True, headers={"User-Agent": UA})
h = c.get("https://www.miguvideo.com/").text
js = list(dict.fromkeys(re.findall(r'src="([^"]+\.js)"', h)))
print("js count", len(js))
seen = set()
for src in js:
    u = src if src.startswith("http") else "https://www.miguvideo.com" + src
    try:
        t = c.get(u).text
    except Exception:
        continue
    for m in re.findall(r'["\']([^"\']{0,60}playurl[^"\']{0,80})["\']', t):
        if m not in seen and len(m) < 160:
            seen.add(m)
            print("%-46s %s" % (src[-44:], m))
