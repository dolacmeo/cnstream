#!/usr/bin/env python3
"""发现器：从 TVBox 配置索引读取配置，抽取 lives 清单与 maccms 接口。

产出 catalog/discovered.json，供 collect.py 第二阶段并入。
只做发现，不探测；成人向条目按红线过滤。
"""
import hashlib
import json
import os
import re
import sys
from urllib.parse import urlsplit

import httpx

sys.stdout.reconfigure(encoding="utf-8", errors="replace")
os.environ["NO_PROXY"] = "localhost,127.0.0.1"

ADULT = re.compile(r"NSFW|成人|色情|福利|约炮|18\+|🔞|伦理|里番", re.I)
INDEX = "https://raw.githubusercontent.com/TVboxorg/TVbox/main/dist/list.json"
client = httpx.Client(timeout=30, follow_redirects=True, trust_env=True,
                      headers={"User-Agent": "Mozilla/5.0 cnstream-recon"})


def fetch_text(url):
    r = client.get(url)
    if r.status_code != 200:
        return None, "http %s" % r.status_code
    return r.text, None


def idna_url(url):
    try:
        sp = urlsplit(url)
        host = (sp.hostname or "").encode("idna").decode("ascii")
        netloc = host + ((":%d" % sp.port) if sp.port else "")
        return sp._replace(netloc=netloc).geturl()
    except Exception:
        return None


items = json.loads(fetch_text(INDEX)[0]).get("items") or []
picked = [it for it in items if it.get("ok")][:14]
print("配置索引 %d 条，取 ok=%d 条" % (len(items), len(picked)))

lists, apis = [], []
seen_api, seen_list = set(), set()
for it in picked:
    url = idna_url(it.get("url") or "")
    if not url:
        print("%-14s 跳过（IDN 失败）" % it.get("name")); continue
    text, err = fetch_text(url)
    if text is None:
        print("%-14s %-60s %s" % (it.get("name", "")[:14], url[:58], err)); continue
    n_api = n_list = 0
    try:
        cfg = json.loads(text)
    except Exception:
        print("%-14s %-60s 非 JSON（%d B）" % (it.get("name", "")[:14], url[:58], len(text)))
        continue
    for site in cfg.get("sites") or []:
        api = (site.get("api") or "").strip()
        if not re.search(r"/api\.php/provide/vod", api, re.I):
            continue
        name = site.get("name") or api
        if ADULT.search(name):
            continue
        key = api.rstrip("/").lower()
        if key in seen_api:
            continue
        seen_api.add(key)
        apis.append({"name": name[:60], "api": api.rstrip("/"), "from": url})
        n_api += 1
    for live in cfg.get("lives") or []:
        lu = (live.get("url") or "").strip()
        if not lu or not lu.lower().startswith(("http://", "https://")):
            continue
        key = lu.lower()
        if key in seen_list:
            continue
        seen_list.add(key)
        lists.append({"name": (live.get("name") or "lives")[:60], "url": lu, "from": url})
        n_list += 1
    print("%-14s %-58s sites %3d  lives %3d  +api %3d  +list %2d" % (
        it.get("name", "")[:14], url[:56], len(cfg.get("sites") or []), len(cfg.get("lives") or []), n_api, n_list))

doc = {"schema": "cnstream/discovered/v1", "generatedAt": None,
       "source": INDEX, "configs": len(picked), "vod_apis": apis, "lists": lists}
path = "catalog/discovered.json"
open(path, "w", encoding="utf-8").write(json.dumps(doc, ensure_ascii=False, indent=1))
print("\n发现结果：%d 个 maccms 接口 / %d 个直播清单候选 -> %s" % (len(apis), len(lists), path))