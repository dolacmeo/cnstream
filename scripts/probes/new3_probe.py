import json, os, re, sys
import httpx
sys.stdout.reconfigure(encoding="utf-8", errors="replace")
os.environ["NO_PROXY"] = "localhost,127.0.0.1"
UA = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 Chrome/124 Safari/537.36"
c = httpx.Client(timeout=15, trust_env=True, follow_redirects=True, headers={"User-Agent": UA, "Referer": "https://www.miguvideo.com/"})
# 咪咕
h = {"appId": "miguvideo", "terminalId": "www", "Referer": "https://www.miguvideo.com/", "User-Agent": UA}
for rid in ("120000173758",):
    try:
        r = c.get("https://app-sc.miguvideo.com/vms-match/v3/staticcache/basic/basic-data/%s" % rid, headers=h)
        j = r.json()
        pid = (j.get("body") or {}).get("pId")
        print("migu basic", r.status_code, "pId", pid)
        if pid:
            rr = c.get("https://webapi.miguvideo.com/gateway/playurl/v3/play/playurl", params={"contId": pid, "rateType": 3}, headers=h)
            jj = rr.json()
            ui = (jj.get("body") or {}).get("urlInfo") or {}
            print(" playurl", rr.status_code, "keys", list(ui.keys())[:5], "url", str(ui.get("url"))[:120])
    except Exception as e:
        print("migu ERR", type(e).__name__, e)
# 花椒 / 酷狗 首页找房号
for name, u, pat in [("huajiao", "https://www.huajiao.com/", r"liveid=(\d{5,14})|huajiao\.com/l/(\d+)"),
                     ("kugou", "https://fanxing.kugou.com/", r"roomId[=/](\d{3,12})|/room/(\d+)")]:
    try:
        r = c.get(u)
        ids = list(dict.fromkeys([x for tup in re.findall(pat, r.text) for x in tup if x]))[:5]
        print(name, r.status_code, len(r.text), "ids", ids)
    except Exception as e:
        print(name, "ERR", type(e).__name__)
