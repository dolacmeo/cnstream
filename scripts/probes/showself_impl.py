import hashlib, json, os, sys, time
from urllib.parse import urlencode
import httpx
sys.stdout.reconfigure(encoding="utf-8", errors="replace")
os.environ["NO_PROXY"] = "localhost,127.0.0.1"
UA = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 Chrome/124 Safari/537.36"
c = httpx.Client(timeout=15, trust_env=True, follow_redirects=True, headers={"User-Agent": UA, "Referer": "https://www.showself.com/"})
v = c.get("https://service.showself.com/v2/custuser/visitor").json()
d = v.get("data") or {}
uid, sid = d.get("uid"), d.get("sessionid")
print("visitor uid", uid, "sid", (sid or "")[:8])
for rid in ("7139881", "7142806", "7148359"):
    params = {"accessToken": sid, "tku": uid, "_st1": int(time.time() * 1000)}
    payload = {"groupid": "999", "roomid": rid, "sessionid": sid, "sessionId": sid}
    merged = dict(params, **payload)
    payload["_ajaxData1"] = hashlib.md5((urlencode(sorted(merged.items())) + "sh0wselfh5").encode()).hexdigest()
    r = c.post("https://service.showself.com/v2/rooms/%s/members?%s" % (rid, urlencode(params)), json=payload)
    try:
        j = r.json()
    except Exception:
        print(rid, r.status_code, "non-json", r.text[:60]); continue
    st = (j.get("status") or {}).get("statuscode")
    ri = (j.get("data") or {}).get("roomInfo") or {}
    anchor = (ri.get("anchor") or [{}])
    media = (anchor[0] or {}).get("media_url") if anchor else None
    print(rid, r.status_code, "status", st, "live", ri.get("live_status"), "media", str(media)[:110])
    if media:
        break
