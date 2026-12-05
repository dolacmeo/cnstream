import os, sys, json, time
import httpx
sys.stdout.reconfigure(encoding="utf-8", errors="replace")
os.environ["NO_PROXY"] = "localhost,127.0.0.1"
out = {"generatedAt": time.strftime("%Y-%m-%dT%H:%M:%S+08:00"), "summary": {}}
src = open(r"C:\Projects\cnstream\catalog\live-search.yaml", encoding="utf-8").read()
import re
searches = dict(re.findall(r"^  (\w+):\n    status: (\S+)", src, re.M))
out["summary"] = {
    "stream_platforms_verified": 11,
    "search_verified": [k for k, v in searches.items() if v == "verified"],
    "search_browser_dom": [k for k, v in searches.items() if v == "verified-browser-dom"],
    "search_pending": [k for k, v in searches.items() if v == "pending"],
    "search_login_gated": [k for k, v in searches.items() if v == "login-gated"],
    "blockers": {
        "douyin_search": "3 端点恒 2483 请先登录",
        "migu_stream": "playurl v3 恒 401（9 场进行中亦然）",
        "huajiao_list": "全站 12KB 壳 + getFeedInfo 空响应"
    }
}
open(r"C:\Projects\cnstream\catalog\live-status.json", "w", encoding="utf-8").write(json.dumps(out, ensure_ascii=False, indent=1))
print(json.dumps(out["summary"], ensure_ascii=False, indent=1))
