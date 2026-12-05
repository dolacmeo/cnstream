import base64, json, os, re, sys
import httpx
sys.stdout.reconfigure(encoding="utf-8", errors="replace")
os.environ["NO_PROXY"] = "localhost,127.0.0.1"
UA = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 Chrome/124 Safari/537.36"
cap = json.load(open(r"C:\Projects\cnstream\catalog\browser-huya.json", encoding="utf-8"))["huya"]
cookie = cap.get("cookie") or ""
print("cookie len", len(cookie))
c = httpx.Client(timeout=12, trust_env=True, follow_redirects=True, headers={"User-Agent": UA, "Cookie": cookie, "Referer": "https://www.huya.com/257085"})
# 1) m.huya.com 原始 liveLineUrl
page = c.get("https://m.huya.com/257085", headers={"User-Agent": "Mozilla/5.0 (Linux; Android 11) Mobile Safari"}).text
m = re.search(r'"liveLineUrl":"([\s\S]*?)",', page)
print("has liveLineUrl", bool(m))
if m:
    line = base64.b64decode(m.group(1)).decode("utf-8", "replace")
    raw = ("https:" + line) if line.startswith("//") else line
    for u in (raw, raw.replace("tx.hls.huya.com", "al.hls.huya.com")):
        try:
            with c.stream("GET", u) as r:
                buf = b""
                for p in r.iter_bytes(1024):
                    buf += p
                    if len(buf) >= 1024: break
            print(r.status_code, buf[:10])
        except Exception as e:
            print("ERR", type(e).__name__)
# 2) www profileRoom（服务端可能已算好 anti-code）
r = c.get("https://www.huya.com/cache.php", params={"m": "Live", "do": "profileRoom", "roomid": 257085})
print("profileRoom", r.status_code, len(r.text), r.text[:120].replace("\n", " "))
