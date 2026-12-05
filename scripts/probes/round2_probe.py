import os, re, sys
import httpx
sys.stdout.reconfigure(encoding="utf-8", errors="replace")
os.environ["NO_PROXY"] = "localhost,127.0.0.1"
UA = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 Chrome/124 Safari/537.36"
c = httpx.Client(timeout=25, trust_env=True, follow_redirects=True, headers={"User-Agent": UA})
for js in ("/mgs/common/migugeneral/prd/general.js", "/mgs/common/miguvendor/prd/common_mgvendor.js"):
    r = c.get("https://www.miguvideo.com" + js)
    t = r.text
    hits = re.findall(r'["\'](/[a-zA-Z0-9_\-/]*vms[a-zA-Z0-9_\-/]*|/[a-zA-Z0-9_\-/]*match[a-zA-Z0-9_\-/]*)["\']', t)[:10]
    print(js, r.status_code, len(t), list(dict.fromkeys(hits))[:8])
