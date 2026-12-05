import base64, hashlib, json, os, re, sys, time
import httpx
sys.stdout.reconfigure(encoding="utf-8", errors="replace")
os.environ["NO_PROXY"] = "localhost,127.0.0.1"
MUA = "Mozilla/5.0 (Linux; Android 11) AppleWebKit/537.36 Chrome/124 Mobile Safari/537.36"
c = httpx.Client(timeout=10, trust_env=True, follow_redirects=True, headers={"User-Agent": MUA})

def head(url, ref, origin=None):
    h = {"Referer": ref}
    if origin: h["Origin"] = origin
    try:
        with c.stream("GET", url, headers=h) as r:
            if r.status_code != 200: return "HTTP %s" % r.status_code
            buf = b""
            for part in r.iter_bytes(1024):
                buf += part
                if len(buf) >= 1024: break
        return "OK" if (buf.startswith(b"FLV") or b"#EXTM3U" in buf) else buf[:10]
    except Exception as e:
        return "ERR " + type(e).__name__

# 虎牙多 CDN
ids = re.findall(r"www\.huya\.com/(\d{4,10})", c.get("https://www.huya.com/g/1").text)[:2]
for rid in ids:
    page = c.get("https://m.huya.com/%s" % rid, headers={"User-Agent": MUA}).text
    m = re.search(r'"liveLineUrl":"([\s\S]*?)",', page)
    if not m: continue
    line = base64.b64decode(m.group(1)).decode("utf-8", "replace")
    if not line: continue
    raw = ("https:" + line) if line.startswith("//") else line
    path = raw.split("/src/")[-1]
    for host in ("al.hls.huya.com", "tx.hls.huya.com", "hw.hls.huya.com", "al.flv.huya.com"):
        ext = "m3u8" if "hls" in host else "flv"
        u = "https://%s/src/%s" % (host, path)
        if ext == "flv": u = u.replace(".m3u8", ".flv")
        print("huya", host, head(u, "https://www.huya.com/", "https://www.huya.com"))
    break

# 斗鱼多 CDN（直接拼 rtmp_live）
r = c.get("https://www.douyu.com/gapi/rkc/directory/2_1/1")
rids = [it.get("rid") for it in ((r.json().get("data") or {}).get("rl") or [])][:2]
for rid in rids:
    t13 = str(int(time.time() * 1000))
    auth = hashlib.md5((str(rid) + t13).encode()).hexdigest()
    rr = c.post("https://playweb.douyucdn.cn/lapi/live/hlsH5Preview/%s" % rid,
                data={"rid": rid, "did": "10000000000000000000000000001501"},
                headers={"rid": str(rid), "time": t13, "auth": auth, "User-Agent": MUA, "Referer": "https://m.douyu.com/"})
    rtmp = (rr.json().get("data") or {}).get("rtmp_live") or ""
    print("\ndouyu rtmp:", rtmp[:120])
    for host in ("hw-tct.douyucdn.cn", "txhls.douyucdn.cn", "hd.douyucdn.cn", "hlsa.douyucdn.cn", "dyscdnali3.douyucdn.cn"):
        u = "https://%s/live/%s" % (host, rtmp)
        print("douyu", host, head(u, "https://www.douyu.com/"))
    break

# YY：docs 里 ssid
r = c.get("https://www.yy.com/apiSearch/doSearch.json", params={"q": "热门", "t": 120, "n": 1, "s": 0},
          headers={"Referer": "https://www.yy.com/search?type=120"})
docs = (((r.json().get("data") or {}).get("searchResult") or {}).get("response") or {}).get("120", {}).get("docs") or []
live = [d for d in docs if isinstance(d, dict) and d.get("liveOn") and d.get("ssid")]
print("\nyy live docs", len(live), [(d.get("ssid"), d.get("yynum")) for d in live[:3]])
for d in live[:3]:
    rid = d["ssid"]
    rr = c.get("https://interface.yy.com/hls/new/get/%s/%s/1200" % (rid, rid),
               params={"source": "wapyy", "callback": "jsonp3"}, headers={"Referer": "https://wap.yy.com/"})
    t = rr.text.strip()
    if t.startswith("jsonp3("): t = t[7:].rstrip(");")
    try: j = json.loads(t)
    except Exception: j = {}
    print("yy", rid, "hls", j.get("hls"), "keys", list(j.keys())[:8])
