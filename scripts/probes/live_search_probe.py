import os, re, sys
import httpx
sys.stdout.reconfigure(encoding="utf-8", errors="replace")
os.environ["NO_PROXY"] = "localhost,127.0.0.1"
UA = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 Chrome/124 Safari/537.36"
c = httpx.Client(timeout=12, trust_env=True, follow_redirects=True, headers={"User-Agent": UA})
Q = "游戏"
tests = [
 ("bili-v1", "https://api.live.bilibili.com/xlive/web-interface/v1/search/searchRoomByKeyword", {"keyword": Q, "page": 1, "page_size": 10, "platform": "web"}, "https://live.bilibili.com/"),
 ("bili-room", "https://api.live.bilibili.com/room/v1/room/search", {"keyword": Q}, "https://live.bilibili.com/"),
 ("douyu-rec", "https://www.douyu.com/japi/search/api/getSearchRec", {"kw": Q}, "https://www.douyu.com/"),
 ("acfun-ch", "https://api.channel.acfun.cn/search", {"keyword": Q}, "https://live.acfun.cn/"),
 ("huya-cache", "https://www.huya.com/cache.php", {"m": "Search", "do": "search", "k": Q}, "https://www.huya.com/"),
 ("ks-v2", "https://live.kuaishou.com/live_api/liveroom/search", {"keyword": Q, "page": 1}, "https://live.kuaishou.com/"),
 ("dy-ies", "https://www.iesdouyin.com/web/api/v2/live/search/", {"keyword": Q}, "https://live.douyin.com/"),
]
for name, u, params, ref in tests:
    try:
        r = c.get(u, params=params, headers={"Referer": ref})
        t = r.text
        ids = re.findall(r'"(?:roomid|rid|roomId|ccid|uid|ssid|web_rid|id)"\s*:\s*"?(\d{4,20})', t)
        print("%-12s %3d %7d ids=%-4d %s" % (name, r.status_code, len(t), len(set(ids)), t[:60].replace("\n", " ")))
    except Exception as e:
        print("%-12s ERR %s" % (name, type(e).__name__))
