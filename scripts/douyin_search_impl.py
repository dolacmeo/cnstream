import json, os, random, re, string, sys, time
sys.path.insert(0, r"C:\Projects\cnstream\scripts")
import httpx
from ab_sign import ab_sign
sys.stdout.reconfigure(encoding="utf-8", errors="replace")
os.environ["NO_PROXY"] = "localhost,127.0.0.1"
UA = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/124.0.0.0 Safari/537.36"
ms = "".join(random.choices(string.ascii_letters + string.digits, k=107)) + "=="
params = {
    "device_platform": "webapp", "aid": "6383", "channel": "channel_pc_web",
    "search_channel": "aweme_live", "keyword": "游戏", "search_source": "switch_tab",
    "query_correct_type": "1", "is_filter_search": "0", "from_group_id": "",
    "offset": "0", "count": "10", "pc_client_type": "1", "version_code": "170400",
    "version_name": "17.4.0", "cookie_enabled": "true", "screen_width": "1920",
    "screen_height": "1080", "browser_language": "zh-CN", "browser_platform": "Win32",
    "browser_name": "Chrome", "browser_version": "124.0.0.0", "browser_online": "true",
    "engine_name": "Blink", "engine_version": "124.0.0.0", "os_name": "Windows",
    "os_version": "10", "cpu_core_num": "8", "device_memory": "8", "platform": "PC",
    "downlink": "10", "effective_type": "4g", "round_trip_time": "50",
    "msToken": ms, "a_bogus": "",
}
qs = "&".join("%s=%s" % (k, v) for k, v in params.items() if k != "a_bogus")
params["a_bogus"] = ab_sign(qs, UA)
c = httpx.Client(timeout=20, trust_env=True, follow_redirects=True,
                 headers={"User-Agent": UA, "Referer": "https://www.douyin.com/search/%E6%B8%B8%E6%88%8F?type=live",
                          "Cookie": "__ac_nonce=0" + str(int(time.time()))})
for path in ("https://www.douyin.com/aweme/v1/web/general/search/single/",
             "https://www.douyin.com/aweme/v1/web/live/search/"):
    try:
        r = c.get(path, params=params)
        t = r.text
        print(path.split("/web/")[1], r.status_code, len(t), t[:140].replace("\n", " "))
        if r.status_code == 200 and len(t) > 200:
            break
    except Exception as e:
        print("ERR", type(e).__name__)
