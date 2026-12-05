import json, os, sys
import httpx
sys.stdout.reconfigure(encoding="utf-8", errors="replace")
os.environ["NO_PROXY"] = "localhost,127.0.0.1"
UA = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 Chrome/124 Safari/537.36"
c = httpx.Client(timeout=12, trust_env=True, follow_redirects=True, headers={"User-Agent": UA})
def show(name, u, p, ref):
    try:
        r = c.get(u, params=p, headers={"Referer": ref})
        t = r.text
        print("\n%-14s %s %7d %s" % (name, r.status_code, len(t), t[:220].replace("\n", " ")))
        return r
    except Exception as e:
        print(name, "ERR", type(e).__name__)
        return None

show("bili-rank", "https://api.bilibili.com/x/web-interface/ranking/v2", {"rid": 0, "type": "all"}, "https://www.bilibili.com/")
show("mgtv-hot", "https://pcweb.api.mgtv.com/ranking/node/hotlist", {"type": "1", "page": 1, "size": 20}, "https://www.mgtv.com/")
r = show("iqiyi-rec", "https://pcw-api.iqiyi.com/search/recommend/list", {"channel_id": 1, "data_type": 1, "mode": 11, "page_id": 1, "ret_num": 5}, "https://www.iqiyi.com/")
if r is not None:
    j = r.json()
    data = j.get("data") or {}
    print("  code:", j.get("code"), "data keys:", list(data.keys())[:6] if isinstance(data, dict) else type(data).__name__)
    lst = data.get("list") if isinstance(data, dict) else None
    if lst:
        print("  第一条:", {k: (str(lst[0].get(k))[:40]) for k in list(lst[0].keys())[:8]})
# 芒果其他入口
show("mgtv-variety", "https://pcweb.api.mgtv.com/variety/index", {"page": 1}, "https://www.mgtv.com/")
show("mgtv-channel", "https://pcweb.api.mgtv.com/channel/index", {"channel_id": 1, "page": 1}, "https://www.mgtv.com/")
# 腾讯 POST rpc
try:
    r = c.post("https://pbaccess.video.qq.com/trpc.universal_backend_service.page_server_rpc.PageServer/GetPageData",
               params={"video_appid": 3000010, "vplatform": 2},
               json={"page_params": {"page_type": "channel", "channel_id": "100113", "page_size": "20"}, "page_context": ""},
               headers={"Referer": "https://v.qq.com/"})
    print("\nqq-rpc", r.status_code, len(r.text), r.text[:150].replace("\n", " "))
except Exception as e:
    print("qq-rpc ERR", type(e).__name__)
