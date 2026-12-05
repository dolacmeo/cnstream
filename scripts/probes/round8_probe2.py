import os, re, sys
import httpx
sys.stdout.reconfigure(encoding="utf-8", errors="replace")
os.environ["NO_PROXY"] = "localhost,127.0.0.1"
UA = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 Chrome/124 Safari/537.36"
c = httpx.Client(timeout=15, trust_env=True, follow_redirects=True, headers={"User-Agent": UA})
# showself visitor
try:
    r = c.get("https://service.showself.com/v2/custuser/visitor", headers={"Referer": "https://www.showself.com/"})
    print("showself visitor", r.status_code, r.text[:200])
except Exception as e:
    print("showself ERR", type(e).__name__)
# pptv suning section list
for u in ("http://sportlive.suning.com/slsp-web/cms/competitionschedule/v1/detail/section.do",
          "http://sportlive.suning.com/slsp-web/cms/competitionschedule/v1/list.do"):
    try:
        r = c.get(u, params={"sectionId": "184978"})
        print(u.rsplit("/", 1)[-1], r.status_code, len(r.text), r.text[:150].replace("\n", " "))
    except Exception as e:
        print(u.rsplit("/", 1)[-1], "ERR", type(e).__name__)
# iqiyi sports live list
try:
    r = c.get("https://sports.iqiyi.com/resource/pcw/schedule", headers={"Referer": "https://sports.iqiyi.com/"})
    print("iqiyi sched", r.status_code, len(r.text), r.text[:150].replace("\n", " "))
except Exception as e:
    print("iqiyi ERR", type(e).__name__)
