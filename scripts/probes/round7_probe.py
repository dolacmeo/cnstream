import os, re, sys, time, uuid, json
import httpx
sys.stdout.reconfigure(encoding="utf-8", errors="replace")
os.environ["NO_PROXY"] = "localhost,127.0.0.1"
UA = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/121.0.0.0 Safari/537.36 Edg/121.0.0.0"
h = {"User-Agent": UA, "origin": "https://www.miguvideo.com", "referer": "https://www.miguvideo.com/",
     "appCode": "miguvideo_default_www", "appId": "miguvideo", "channel": "H5"}
c = httpx.Client(timeout=20, trust_env=True, follow_redirects=True, headers=h)
pid = "969970405"  # 进行中赛事 120000603278 的 pId
params = {"contId": pid, "rateType": "3", "clientId": str(uuid.uuid4()), "timestamp": int(time.time()*1000),
          "flvEnable": "true", "xh265": "false", "chip": "mgwww", "channelId": ""}
r = c.get("https://webapi.miguvideo.com/gateway/playurl/v3/play/playurl", params=params)
print("migu playurl", r.status_code, len(r.text), r.text[:220].replace("\n", " "))
try:
    j = r.json()
    print(" code", j.get("code"), "body keys", list((j.get("body") or {}).keys())[:8])
    ui = ((j.get("body") or {}).get("urlInfo") or {})
    print(" url", str(ui.get("url"))[:180])
except Exception as e:
    print(" parse ERR", type(e).__name__)

# huajiao 房间页换 UA
for ua_name, ua in [("desktop", UA), ("iphone", "Mozilla/5.0 (iPhone; CPU iPhone OS 16_0 like Mac OS X) AppleWebKit/605.1.15 Mobile/15E148")]:
    try:
        rr = c.get("https://www.huajiao.com/l/346916204", headers={"User-Agent": ua, "Referer": "https://www.huajiao.com/"})
        t = rr.text
        sn = re.findall(r'"sn":"([^"]+)', t)[:1]
        ch = re.findall(r'"channel":"([^"]+)', t)[:1]
        print("huajiao", ua_name, rr.status_code, len(t), "sn", sn, "channel", ch)
    except Exception as e:
        print("huajiao", ua_name, "ERR", type(e).__name__)
