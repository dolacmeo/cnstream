import os, re, sys
import httpx
sys.stdout.reconfigure(encoding="utf-8", errors="replace")
os.environ["NO_PROXY"] = "localhost,127.0.0.1"
UA = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 Chrome/124 Safari/537.36"
c = httpx.Client(timeout=20, trust_env=True, follow_redirects=True, headers={"User-Agent": UA})
# 花椒：首页引用的 JS
h = c.get("https://www.huajiao.com/").text
js = list(dict.fromkeys(re.findall(r'src="([^"]+\.js)"', h)))
print("huajiao js", js)
for src in js[:6]:
    u = src if src.startswith("http") else "https://www.huajiao.com" + src
    try:
        rr = c.get(u)
        hits = list(dict.fromkeys(re.findall(r'["\'](https?://[a-z0-9.\-]+\.(?:huajiao|api)\.com/[a-zA-Z0-9/_.\-]{3,60})["\']', rr.text)))[:5]
        live = list(dict.fromkeys(re.findall(r'liveid', rr.text)))[:1]
        if hits:
            print(" ", u[-40:], len(rr.text), hits[:3], live)
    except Exception as e:
        pass
# 咪咕 basic-data 里是否直接有 url/playUrl
bd = c.get("https://vms-sc.miguvideo.com/vms-match/v6/staticcache/basic/basic-data/120000601741/miguvideo").text
print("\nmigu basic-data url hits", list(dict.fromkeys(re.findall(r'(https?://[^"\']+\.(?:m3u8|flv|mp4|m3u8\\?)[^"\']*)', bd)))[:3])
print("playUrl fields", list(dict.fromkeys(re.findall(r'"(playUrl|liveUrl|url|play_url)"\s*:', bd)))[:5])
