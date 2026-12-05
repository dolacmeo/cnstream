import os, sys, json, re
import httpx
sys.stdout.reconfigure(encoding="utf-8", errors="replace")
os.environ["NO_PROXY"] = "localhost,127.0.0.1"
c = httpx.Client(timeout=20, trust_env=True, follow_redirects=True,
                 headers={"User-Agent": "Mozilla/5.0 (Windows NT 10.0; Win64; x64)"})
def get(u, ref):
    try:
        r = c.get(u, headers={"Referer": ref})
        t = r.text
        ids = re.findall(r'"roomid":(\d+)', t) + re.findall(r'"roomId":(\d+)', t) + re.findall(r'www\.huya\.com/(\d{4,10})', t)
        return r.status_code, len(t), len(set(ids)), t[:100].replace("\n", " ")
    except Exception as e:
        return "ERR", 0, 0, type(e).__name__
print("== bilibili 列表 ==")
for name, u in [
 ("second/getList", "https://api.live.bilibili.com/xlive/web-interface/v1/second/getList?platform=web&parent_area_id=0&area_id=0&sort_type=&page=1"),
 ("getListByArea", "https://api.live.bilibili.com/xlive/web-interface/v1/second/getListByArea?platform=web&sort=online&page_size=30&page=1&area_id=0"),
 ("area/getRoomList", "https://api.live.bilibili.com/room/v1/area/getRoomList?platform=web&parent_area_id=1&cate_id=0&area_id=0&sort_type=online&page=1&page_size=30"),
 ("recommend100", "https://api.live.bilibili.com/room/v1/room/get_user_recommend?page=1&page_size=100"),
]:
    print(" ", name, get(u, "https://live.bilibili.com/"))
print("== huya 分类页 ==")
for g in (1, 2, 3, 4, 5):
    print("  g/%d" % g, get("https://www.huya.com/g/%d" % g, "https://www.huya.com/"))
print("== douyu 列表 ==")
for name, u in [
 ("gapi", "https://www.douyu.com/gapi/rkc/directory/2_1/1"),
 ("japi", "https://www.douyu.com/japi/weblist/apinc/allpage/6/1"),
 ("mapi", "https://m.douyu.com/api/room/list?page=1&type="),
]:
    print(" ", name, get(u, "https://www.douyu.com/"))
print("== acfun ==")
for name, u in [
 ("channel", "https://api.channel.acfun.cn/list?channelId=1&page=1"),
 ("live-api", "https://live.acfun.cn/api/channel/list?page=1&pageSize=30"),
 ("www", "https://www.acfun.cn/live/list"),
]:
    print(" ", name, get(u, "https://live.acfun.cn/"))
