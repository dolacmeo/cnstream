#!/usr/bin/env python3
"""格式转换器 v2：不严格解析 JSON，直接正则扫原始文本，兼容：
  - 订阅索引（#名称 + 相对/绝对路径）
  - TVBox 配置（lives[].url、channels[].urls、proxy://...&ext=<base64>）
  - 任何内嵌 m3u/txt 链接与 maccms 接口
产出：追加 catalog/sources.yaml（只加探测通过的）；maccms 写入 catalog/extra-vod-apis.json。
"""
import base64
import hashlib
import json
import os
import re
import sys
import pathlib
from urllib.parse import urljoin, urlsplit

import httpx
import yaml

sys.stdout.reconfigure(encoding="utf-8", errors="replace")
os.environ["NO_PROXY"] = "localhost,127.0.0.1"
ROOT = pathlib.Path(__file__).resolve().parent.parent
TARGETS = [
    "https://raw.githubusercontent.com/lwd461235458/Tvbox-Sin/main/lives/lf_live.txt",
    "https://raw.githubusercontent.com/liu673cn/bug/main/vod/m.json",
    "https://raw.githubusercontent.com/YuanHsing/freed/master/TVBox/meow.json",
]
MACCMS = re.compile(r"https?://[^\s\"'<>]{4,200}/api\.php/provide/vod")
LISTS = re.compile(r"https?://[^\s\"'<>{}]{6,300}?\.(?:m3u8?|txt)(?:\?[^\s\"'<>{}]*)?")
REL = re.compile(r"[\"']?(\./[^\s\"'<>{}]+?\.(?:m3u8?|txt))[\"']?")
PROXY = re.compile(r"ext=([A-Za-z0-9_\-=]{8,})")
HOST_OK = re.compile(r"^[a-z0-9.-]+$", re.I)


def decode_proxy(s):
    raw = s + "=" * (-len(s) % 4)
    for decoder in (base64.urlsafe_b64decode, base64.b64decode):
        try:
            return decoder(raw.encode()).decode("utf-8", "replace")
        except Exception:  # noqa: BLE001
            continue
    return ""


def clean(u):
    u = u.strip().rstrip(".,;)]}\"'，。；）】")
    try:
        host = urlsplit(u).hostname or ""
    except Exception:  # noqa: BLE001
        return None
    if not host or not HOST_OK.match(host):
        return None
    return u


def main():
    c = httpx.Client(timeout=20, trust_env=True, follow_redirects=True, headers={"User-Agent": "cnstream-expand"})
    lists, apis = {}, set()
    for url in TARGETS:
        r = c.get(url)
        if r.status_code != 200:
            print("skip", url, r.status_code)
            continue
        base = url.rsplit("/", 1)[0] + "/"
        text = r.text
        found = 0
        for m in MACCMS.finditer(text):
            apis.add(m.group(0))
        for m in PROXY.finditer(text):
            plain = decode_proxy(m.group(1))
            if plain.startswith("http"):
                lists.setdefault(plain, plain.rsplit("/", 1)[-1]); found += 1
        for m in LISTS.finditer(text):
            u = clean(m.group(0))
            if u:
                lists.setdefault(u, u.rsplit("/", 1)[-1]); found += 1
        for m in REL.finditer(text):
            u = clean(urljoin(base, m.group(1)[2:]))
            if u:
                lists.setdefault(u, m.group(1)); found += 1
        print("%-56s 发现 %3d 条（接口 %d）" % (url.rsplit("/", 2)[-2] + "/" + url.rsplit("/", 1)[-1], found, len(apis)))

    good = []
    for u, name in list(lists.items())[:80]:
        try:
            r = c.get(u)
            body = r.text[:8000]
            ok = r.status_code == 200 and ("#EXTINF" in body or "#genre#" in body
                                           or re.search(r"(?m)^[^#\n]{1,40},https?://", body))
            if ok:
                good.append((u, name))
        except Exception:  # noqa: BLE001
            pass
    print("探测通过 %d / 候选 %d" % (len(good), len(lists)))

    sources = yaml.safe_load((ROOT / "catalog/sources.yaml").read_text(encoding="utf-8"))
    have = {s["url"] for s in sources["sources"]}
    blocks = []
    for u, name in good:
        if u in have:
            continue
        kind = "m3u" if ".m3u" in u.lower() else "txt"
        sid = "conv-" + hashlib.sha1(u.encode()).hexdigest()[:8]
        safe = (name or sid).replace('"', "").replace("\n", " ")[:60]
        blocks.append("""
  - source_id: %s
    name: %s
    url: %s
    type: iptv
    kind: %s
    origin: community
    priority: p3
    license: unknown
    robots: respect
    enabled: true
    expect_format: %s
    note: 格式转换器解析（订阅索引/TVBox 配置/proxy base64）""" % (sid, safe, u, kind, kind))
    if blocks:
        with open(ROOT / "catalog/sources.yaml", "a", encoding="utf-8") as f:
            f.write("".join(blocks) + "\n")
    (ROOT / "catalog/extra-vod-apis.json").write_text(json.dumps(
        {"schema": "cnstream/extra-vod-apis/v1", "apis": sorted(apis)}, ensure_ascii=False, indent=1), encoding="utf-8")
    print("新增列表源 %d / maccms 接口 %d" % (len(blocks), len(apis)))


main()
