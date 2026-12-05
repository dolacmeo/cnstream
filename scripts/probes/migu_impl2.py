import os, sys, json
import httpx
sys.stdout.reconfigure(encoding="utf-8", errors="replace")
os.environ["NO_PROXY"] = "localhost,127.0.0.1"
UA = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 Chrome/124 Safari/537.36"
c = httpx.Client(timeout=20, trust_env=True, follow_redirects=True, headers={"User-Agent": UA, "Referer": "https://www.miguvideo.com/"})
r = c.get("https://app-sc.miguvideo.com/vms-match/v5/staticcache/basic/all-view-list/120000601741/2/miguvideo")
t = r.text
print("all-view", r.status_code, len(t))
def walk(o, path=""):
    if isinstance(o, dict):
        for k, v in o.items():
            if isinstance(v, str) and ("http" in v and (".m3u8" in v or ".mp4" in v or ".flv" in v)):
                print("URL", path + "." + k, v[:120])
            walk(v, path + "." + k)
    elif isinstance(o, list):
        for i, v in enumerate(o[:3]):
            walk(v, path + "[%d]" % i)
try:
    walk(r.json())
except Exception as e:
    print("ERR", type(e).__name__)
