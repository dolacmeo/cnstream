import os, sys, json, time, random, string
sys.path.insert(0, r"C:\Projects\cnstream\scripts")
import httpx
from ab_sign import ab_sign
sys.stdout.reconfigure(encoding="utf-8", errors="replace")
os.environ["NO_PROXY"] = "localhost,127.0.0.1"
UA = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 Chrome/124 Safari/537.36"
c = httpx.Client(timeout=15, trust_env=True, follow_redirects=True, headers={"User-Agent": UA})
# migu wechat token
for method in ("POST", "GET"):
    try:
        if method == "POST":
            r = c.post("https://webapi.miguvideo.com/gateway/wechat-helper/v1/token/wechat-access-token",
                       json={}, headers={"Referer": "https://www.miguvideo.com/"})
        else:
            r = c.get("https://webapi.miguvideo.com/gateway/wechat-helper/v1/token/wechat-access-token",
                      headers={"Referer": "https://www.miguvideo.com/"})
        print("wechat", method, r.status_code, r.text[:160].replace("\n", " "))
    except Exception as e:
        print("wechat", method, "ERR", type(e).__name__)
# douyin search/item with a_bogus
ms = "".join(random.choices(string.ascii_letters + string.digits, k=107)) + "=="
params = {
 "device_platform": "webapp", "aid": "6383", "channel": "channel_pc_web",
 "keyword": "游戏", "search_channel": "aweme_live", "search_source": "normal_search",
 "query_correct_type": "1", "is_filter_search": "0", "from_group_id": "",
 "offset": "0", "count": "10", "version_code": "170400", "version_name": "17.4.0",
 "cookie_enabled": "true", "browser_language": "zh-CN", "browser_platform": "Win32",
 "browser_name": "Chrome", "browser_version": "124.0.0.0", "browser_online": "true",
 "engine_name": "Blink", "engine_version": "124.0.0.0", "os_name": "Windows", "os_version": "10",
 "platform": "PC", "msToken": ms,
}
qs = "&".join("%s=%s" % (k, v) for k, v in params.items())
params["a_bogus"] = ab_sign(qs, UA)
r = c.get("https://www.douyin.com/aweme/v1/web/search/item/", params=params,
          headers={"Referer": "https://www.douyin.com/search/%E6%B8%B8%E6%88%8F?type=live"})
j = r.json()
print("dy search/item", r.status_code, "status_code", j.get("status_code"), "list", len(j.get("aweme_list") or []), "msg", j.get("status_msg"))
