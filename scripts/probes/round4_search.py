import os, sys, json
import httpx
sys.stdout.reconfigure(encoding="utf-8", errors="replace")
os.environ["NO_PROXY"] = "localhost,127.0.0.1"
tok = os.environ.get("GITHUB_TOKEN")
c = httpx.Client(timeout=25, trust_env=True, follow_redirects=True,
                 headers={"Accept": "application/vnd.github+json", "User-Agent": "cnstream",
                          **({"Authorization": "Bearer " + tok} if tok else {})})
for q in ["mgdbId miguvideo", "huajiao liveid api", "huajiao live list api"]:
    r = c.get("https://api.github.com/search/code", params={"q": q, "per_page": 5})
    d = r.json()
    print("\n##", q, d.get("total_count"))
    for it in (d.get("items") or [])[:5]:
        print("  %-40s %s" % (it["repository"]["full_name"], it["path"]))
# 花椒 Electron latest.yml
r = c.get("https://pclive.huajiao.com/release/latest.yml")
print("\nhuajiao latest.yml", r.status_code, len(r.text))
print(r.text[:400])
