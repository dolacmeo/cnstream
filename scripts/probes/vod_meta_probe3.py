import os, re, sys, json
import httpx
sys.stdout.reconfigure(encoding="utf-8", errors="replace")
os.environ["NO_PROXY"] = "localhost,127.0.0.1"
UA = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 Chrome/124 Safari/537.36"
c = httpx.Client(timeout=12, trust_env=True, follow_redirects=True, headers={"User-Agent": UA})
h = c.get("https://www.mgtv.com/").text
vids = list(dict.fromkeys(re.findall(r'mgtv\.com/(?:b|l)/\d+/(\d+)\.html', h)))[:3]
print("mgtv 首页 vid:", vids)
if vids:
    r = c.get("https://pcweb.api.mgtv.com/video/info", params={"vid": vids[0]}, headers={"Referer": "https://www.mgtv.com/"})
    print("video/info", r.status_code, r.text[:180].replace("\n", " "))
    r2 = c.get("https://pcweb.api.mgtv.com/episode/list", params={"video_id": vids[0], "page": 1, "size": 10},
               headers={"Referer": "https://www.mgtv.com/"})
    print("episode/list", r2.status_code, r2.text[:150].replace("\n", " "))
# 优酷列表
try:
    r = c.get("https://list.youku.com/show/id_zcc0000000000000.html", headers={"Referer": "https://www.youku.com/"})
    print("\nyouku list", r.status_code, len(r.text))
except Exception as e:
    print("youku ERR", type(e).__name__)
# 腾讯 vv.video.qq.com 元信息
try:
    r = c.get("https://vv.video.qq.com/getinfo", params={"vids": "x001", "platform": 10201, "otype": "json"},
              headers={"Referer": "https://v.qq.com/"})
    print("qq getinfo", r.status_code, r.text[:140].replace("\n", " "))
except Exception as e:
    print("qq ERR", type(e).__name__)
