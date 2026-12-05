import datetime, hashlib, os, re, sys, time
import httpx
sys.stdout.reconfigure(encoding="utf-8", errors="replace")
os.environ["NO_PROXY"] = "localhost,127.0.0.1"
UA = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 Chrome/124 Safari/537.36"
def md5(s): return hashlib.md5(s.encode()).hexdigest()

# 从上游源码取 keys（不打印）
src = httpx.get("https://raw.githubusercontent.com/develop202/migu_video/main/utils/ddCalcuURL.js",
                timeout=25, follow_redirects=True, trust_env=True).text
m = re.search(r'"android":\s*\{(.*?)\}', src, re.S)
blk = m.group(1)
KEYS = re.search(r'"keys":\s*"([^"]+)"', blk).group(1)
WORDS = re.findall(r"'([^']*)'", re.search(r'"words":\s*\[(.*?)\]', blk).group(1))
THIRD = int(re.search(r'"thirdReplaceIndex":\s*(\d+)', blk).group(1))
SUFFIX = re.search(r'"suffix":\s*"([^"]+)"', blk).group(1)
print("keys len", len(KEYS), "words", WORDS, "third", THIRD, "suffix", SUFFIX)

def ddcalcu(puData, programId, rateType, userId=""):
    words = list(WORDS)
    if str(rateType) == "2":
        words[0] = "v"
    out = []
    for i in range(len(puData) // 2):
        out.append(puData[len(puData) - i - 1])
        out.append(puData[i])
        if i == 1:
            out.append(words[0])
        elif i == 2:
            out.append(KEYS[int(datetime.datetime.now().strftime("%Y%m%d")[0])])
        elif i == 3:
            out.append(KEYS[int(str(programId)[THIRD])])
        elif i == 4:
            out.append(words[3])
    return "".join(out)

h = {"AppVersion": "2600037000", "TerminalId": "android",
     "X-UP-CLIENT-CHANNEL-ID": "2600037000-99000-200300220100002",
     "appCode": "miguvideo_default_android", "User-Agent": UA}
pid = "969970405"
ts = str(int(time.time() * 1000))
sign = md5(md5(ts + pid + "26000370") + "3ce941cc3cbc40528bfd1c64f9fdf6c0migu0123")
j = httpx.get("https://play.miguvideo.com/playurl/v1/play/playurl",
              params={"sign": sign, "rateType": 3, "contId": pid, "timestamp": ts, "salt": "1230024",
                      "flvEnable": "true", "super4k": "true"}, headers=h, timeout=20,
              follow_redirects=True, trust_env=True).json()
b = j.get("body") or {}
u = (b.get("urlInfo") or {}).get("url") or ""
rate = (b.get("urlInfo") or {}).get("rateType") or 3
pu = u.split("&puData=")[1] if "&puData=" in u else ""
print("code", j.get("code"), "rateType", rate, "puData", bool(pu))
full = u + "&ddCalcu=" + ddcalcu(pu, pid, rate) + SUFFIX if pu else u
try:
    with httpx.stream("GET", full, headers={"User-Agent": UA, "Referer": "https://www.miguvideo.com/"},
                      timeout=15, follow_redirects=True, trust_env=True) as r2:
        buf = b""
        for p in r2.iter_bytes(1024):
            buf += p
            if len(buf) >= 1024: break
    print("verify", r2.status_code, buf[:32])
except Exception as e:
    print("verify ERR", type(e).__name__)
