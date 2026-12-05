import hashlib, os, sys, time
import httpx
sys.stdout.reconfigure(encoding="utf-8", errors="replace")
os.environ["NO_PROXY"] = "localhost,127.0.0.1"
UA = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 Chrome/124 Safari/537.36"
def md5(s): return hashlib.md5(s.encode()).hexdigest()
SUFFIX = "3ce941cc3cbc40528bfd1c64f9fdf6c0migu0123"
h = {"AppVersion": "2600037000", "TerminalId": "android",
     "X-UP-CLIENT-CHANNEL-ID": "2600037000-99000-200300220100002",
     "appCode": "miguvideo_default_android", "User-Agent": UA}
ts = str(int(time.time() * 1000))
pid = "969970405"
sign = md5(md5(ts + pid + "26000370") + SUFFIX)
r = httpx.get("https://play.miguvideo.com/playurl/v1/play/playurl",
              params={"sign": sign, "rateType": 3, "contId": pid, "timestamp": ts, "salt": "1230024",
                      "flvEnable": "true", "super4k": "true"}, headers=h, timeout=20,
              follow_redirects=True, trust_env=True)
j = r.json()
b = j.get("body") or {}
u = (b.get("urlInfo") or {}).get("url") or ""
print("code", j.get("code"), "rid", j.get("rid"))
print("url len", len(u))
print("has puData:", "puData=" in u)
print(u)
print("\nurlInfo keys:", list((b.get("urlInfo") or {}).keys()))
try:
    rr = httpx.get(u, headers={"User-Agent": UA, "Referer": "https://www.miguvideo.com/"}, timeout=15,
                   follow_redirects=False, trust_env=True)
    print("\nstream", rr.status_code, dict(list(rr.headers.items())[:6]))
    print("body", rr.content[:120])
except Exception as e:
    print("ERR", type(e).__name__, e)
