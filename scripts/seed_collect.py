#!/usr/bin/env python3
"""契约验证用的 bootstrap 采集（一次性脚本，不参与正式流水线）。

目的：用两条已核实的真实源，把 catalog/taxonomy.yaml + data/schema.sql 跑一遍，
确认「条目 -> 去重流 -> 域名表 -> 产物」这条链在真实数据上成立。
正式采集器在 C1 用 cnstream 包重写（fetch/parse/tag 分层 + 单测），本脚本届时删除。

跑法： python scripts/seed_collect.py
"""
import hashlib
import json
import os
import pathlib
import re
import sqlite3
import sys
import time
from datetime import datetime, timedelta, timezone
from urllib.parse import parse_qsl, urlencode, urlsplit, urlunsplit

import httpx
import jsonschema
import yaml

sys.stdout.reconfigure(encoding="utf-8", errors="replace")

ROOT = pathlib.Path(__file__).resolve().parent.parent
TZ = timezone(timedelta(hours=8))
NOW = datetime.now(TZ).isoformat(timespec="seconds")
RUN_ID = datetime.now(TZ).strftime("r%Y%m%dT%H%M%S")

TOKEN_KEYS = {"token", "sign", "expires", "auth", "key", "wssecret", "wstime", "t", "ts"}
PRIVATE_RE = re.compile(
    r"^(127\.|0\.0\.0\.0|10\.|100\.64\.|172\.(1[6-9]|2\d|3[01])\.|192\.168\.|239\.|169\.254\.|\[?::1\]?$)"
)

tax = yaml.safe_load((ROOT / "catalog/taxonomy.yaml").read_text(encoding="utf-8"))
settings = yaml.safe_load((ROOT / "config/settings.yaml").read_text(encoding="utf-8"))
catalog = yaml.safe_load((ROOT / "catalog/sources.yaml").read_text(encoding="utf-8"))
QUALITY = [(r"8k", "uhd8k"), (r"4k", "uhd4k"), (r"1080", "fhd"), (r"720", "hd")]


def q(v):
    return None if v is None else str(v)


def norm_url(raw):
    sp = urlsplit(raw.strip())
    scheme = (sp.scheme or "").lower()
    host = (sp.hostname or "").lower().rstrip(".")
    if scheme not in ("http", "https", "rtmp", "rtsp") or not host:
        return None
    if PRIVATE_RE.search(host):
        return None
    try:
        port = sp.port
    except ValueError:
        return None
    default = (scheme == "http" and port in (None, 80)) or (scheme == "https" and port in (None, 443))
    default = default or (scheme in ("rtmp", "rtsp") and port is None)
    host_net = host if default else "%s:%d" % (host, port)
    pairs = [(k, v) for k, v in parse_qsl(sp.query, keep_blank_values=True) if k.lower() not in TOKEN_KEYS]
    pairs.sort()
    query = urlencode(pairs)
    path = sp.path or "/"
    key = hashlib.sha1(("%s|%s|%s|%s" % (scheme, host_net, path, query)).encode()).hexdigest()[:16]
    return dict(key=key, scheme=scheme, host=host_net, domain=host, path=path, query=query,
                url_norm=urlunsplit((scheme, host_net, path, query, "")))


def tag_entry(name, url, group):
    tags, fields = set(), {}
    for g, vals in (tax.get("group_alias") or {}).items():
        if group and g in group:
            tags.update(vals)
    for rule in tax.get("rules") or []:
        when = rule.get("when") or {}
        name_re, url_re = when.get("name_regex"), when.get("url_regex")
        hit = True
        if name_re:
            hit = hit and bool(re.search(name_re, name or ""))
        if url_re:
            hit = hit and bool(re.search(url_re, url or ""))
        if not hit:
            continue
        tags.update(rule.get("add") or [])
        for k, v in (rule.get("set") or {}).items():
            fields.setdefault(k, v)
    if not tags:
        tags.add("category/unknown")
    quality = "unknown"
    for pat, val in QUALITY:
        if re.search(pat, name or "", re.I):
            quality = val
            break
    return sorted(tags), fields, quality


def parse_m3u(text):
    items, extinf = [], None
    for line in text.splitlines():
        line = line.strip()
        if not line:
            continue
        if line.startswith("#EXTINF"):
            extinf = line
            attrs = dict(re.findall(r'([\w-]+)="([^"]*)"', line))
            name = line.split(",", 1)[1].strip() if "," in line else ""
            items.append({"extinf": extinf, "name": name, "group": attrs.get("group-title"),
                          "tvg_id": attrs.get("tvg-id")})
        elif line.startswith("#"):
            continue
        elif items and items[-1].get("url") is None:
            items[-1]["url"] = line
    return [i for i in items if i.get("url")]


def parse_radio_browser(text):
    data = json.loads(text)
    out = []
    for st in data:
        out.append({"extinf": None, "name": (st.get("name") or "").strip(),
                    "url": st.get("url_resolved") or st.get("url"),
                    "group": (st.get("tags") or "").split(",")[0] or None,
                    "tvg_id": None})
    return [i for i in out if i.get("url")]


PARSERS = {"m3u": parse_m3u, "json": parse_radio_browser}

db = ROOT / "data/state.db"
if db.exists():
    db.unlink()
conn = sqlite3.connect(db)
conn.executescript((ROOT / "data/schema.sql").read_text(encoding="utf-8"))
conn.execute("INSERT INTO run(run_id, started_at, node, egress_region, code_version, stats) VALUES(?,?,?,?,?,?)",
             (RUN_ID, NOW, "DEV-4090X2", "overseas", "seed-0.1", "{}"))

stats = {"sources": 0, "entries": 0, "streams": 0, "domains": 0, "skipped": 0}
skip_reasons, empty_names = {}, 0
streams, domains, tags_counter = {}, {}, {}
os.environ["NO_PROXY"] = "localhost,127.0.0.1"

with httpx.Client(timeout=settings["fetch"]["timeout_s"], follow_redirects=True,
                  trust_env=True, headers={"User-Agent": settings["fetch"]["user_agent"]}) as client:
    for src in catalog["sources"]:
        if not src.get("enabled"):
            continue
        t0 = time.perf_counter()
        body, status, http_status, err = "", "timeout", None, None
        for attempt in range(3):
            try:
                resp = client.get(src["url"])
                body = resp.text
                status = "ok" if resp.status_code == 200 else "http_error"
                http_status, err = resp.status_code, None
                break
            except Exception as exc:  # noqa: BLE001
                err = type(exc).__name__
                time.sleep(2 + attempt * 3)
        ttfb = int((time.perf_counter() - t0) * 1000)
        conn.execute("INSERT INTO source(source_id,name,url,type,kind,origin,priority,license,robots,enabled,"
                     "scope_hint,expect_format,added_at,last_fetch_at,last_status) VALUES(?,?,?,?,?,?,?,?,?,?,?,?,?,?,?)"
                     " ON CONFLICT(source_id) DO UPDATE SET last_fetch_at=excluded.last_fetch_at,"
                     " last_status=excluded.last_status",
                     (src["source_id"], src["name"], src["url"], src["type"], src["kind"], src["origin"],
                      src["priority"], src["license"], src["robots"], 1, src.get("scope_hint"),
                      src.get("expect_format"), NOW, NOW, status))
        conn.execute("INSERT INTO fetch(run_id,source_id,status,http_status,bytes,ttfb_ms,fetched_at,error_note)"
                     " VALUES(?,?,?,?,?,?,?,?)",
                     (RUN_ID, src["source_id"], status, http_status, len(body.encode()), ttfb, NOW, err))
        if status != "ok":
            print("%-28s %s (skipped)" % (src["source_id"], status))
            continue
        stats["sources"] += 1
        parsed = PARSERS.get(src["kind"], lambda _t: [])(body)
        print("%-28s %-4s %5d 条  %5d ms" % (src["source_id"], src["kind"], len(parsed), ttfb))
        for seq, item in enumerate(parsed):
            norm = norm_url(item["url"])
            if norm is None:
                stats["skipped"] += 1
                why = "bad-scheme" if not item["url"].lower().startswith(("http://", "https://", "rtmp://", "rtsp://")) else "private-or-malformed"
                skip_reasons[why] = skip_reasons.get(why, 0) + 1
                continue
            if not (item.get("name") or "").strip():
                empty_names += 1
            tags, fields, quality = tag_entry(item.get("name"), item["url"], item.get("group"))
            protocol = fields.get("protocol", "unknown")
            entry_id = hashlib.sha1(("%s|%s|%d" % (src["source_id"], RUN_ID, seq)).encode()).hexdigest()[:16]
            conn.execute("INSERT OR IGNORE INTO entry(entry_id,run_id,source_id,seq,name,url_raw,group_declared,"
                         "tvg_id,extinf,tags,created_at) VALUES(?,?,?,?,?,?,?,?,?,?,?)",
                         (entry_id, RUN_ID, src["source_id"], seq, item.get("name"), item["url"],
                          item.get("group"), item.get("tvg_id"), item.get("extinf"), json.dumps(tags), NOW))
            stats["entries"] += 1
            for t in tags:
                tags_counter[t] = tags_counter.get(t, 0) + 1
            st = streams.get(norm["key"])
            if st is None:
                streams[norm["key"]] = dict(norm, type=src["type"], protocol=protocol, quality=quality,
                                            tags=tags, sources=[src["source_id"]])
                conn.execute("INSERT INTO stream(stream_key,url_norm,url_example,scheme,host,domain,path,"
                             "query_norm,type,protocol,quality,tags,first_seen,last_seen) "
                             "VALUES(?,?,?,?,?,?,?,?,?,?,?,?,?,?)",
                             (norm["key"], norm["url_norm"], item["url"], norm["scheme"], norm["host"],
                              norm["domain"], norm["path"], norm["query"], src["type"], protocol, quality,
                              json.dumps(tags), NOW, NOW))
            else:
                st["tags"] = sorted(set(st["tags"]) | set(tags))
                st["sources"].append(src["source_id"])
                conn.execute("UPDATE stream SET last_seen=? WHERE stream_key=?", (NOW, norm["key"]))
            conn.execute("INSERT INTO stream_source(stream_key,source_id,first_seen,last_seen,entry_count)"
                         " VALUES(?,?,?,?,1) ON CONFLICT(stream_key,source_id) DO UPDATE SET"
                         " last_seen=excluded.last_seen, entry_count=entry_count+1",
                         (norm["key"], src["source_id"], NOW, NOW))
            d = domains.get(norm["domain"])
            if d is None:
                domains[norm["domain"]] = {"domain": norm["domain"], "streams": {norm["key"]},
                                            "sources": {src["source_id"]}}
            else:
                d["streams"].add(norm["key"])
                d["sources"].add(src["source_id"])

for dom, d in domains.items():
    conn.execute("INSERT INTO domain(domain,first_seen,last_seen,status,status_changed_at,official,"
                 "stream_count,source_count) VALUES(?,?,?,'active',?,0,?,?)",
                 (dom, NOW, NOW, NOW, len(d["streams"]), len(d["sources"])))

stats["streams"] = len(streams)
stats["domains"] = len(domains)
conn.execute("UPDATE run SET finished_at=?, stats=? WHERE run_id=?", (NOW, json.dumps(stats), RUN_ID))
conn.commit()

out = ROOT / "out"
out.mkdir(exist_ok=True)
doc = {
    "schema": "cnstream/domains/v1",
    "generatedAt": NOW,
    "runId": RUN_ID,
    "egressRegion": "overseas",
    "thresholds": {
        "suspectAfterDays": settings["domain"]["suspect_after_days"],
        "deadAfterDays": settings["domain"]["dead_after_days"],
        "authoritativeRegion": settings["domain"]["authoritative_region"],
    },
    "domains": [
        {"domain": dom, "status": "active", "statusChangedAt": NOW, "lastOkAt": None, "lastFailAt": None,
         "failStreakDays": 0, "official": False, "orgGuess": None,
         "streamCount": len(d["streams"]), "sourceCount": len(d["sources"]), "blacklistReason": None}
        for dom, d in sorted(domains.items(), key=lambda kv: -len(kv[1]["streams"]))
    ],
}
(out / "domains.json").write_text(json.dumps(doc, ensure_ascii=False, indent=1), encoding="utf-8")
jsonschema.validate(doc, json.loads((ROOT / "schemas/domains.schema.json").read_text(encoding="utf-8")))

print("\n--- 统计 ---")
print("源 %d / 条目 %d / 去重流 %d / 域名 %d / 跳过 %d"
      % (stats["sources"], stats["entries"], stats["streams"], stats["domains"], stats["skipped"]))
print("标签 top:", ", ".join("%s=%d" % kv for kv in sorted(tags_counter.items(), key=lambda kv: -kv[1])[:8]))
print("协议 top:", ", ".join("%s=%d" % kv for kv in sorted(
    __import__("collections").Counter(s["protocol"] for s in streams.values()).items(), key=lambda kv: -kv[1])[:6]))
top = sorted(domains.items(), key=lambda kv: -len(kv[1]["streams"]))[:5]
print("空名条目:", empty_names, "| 跳过原因:", skip_reasons)
print("域名 top:", ", ".join("%s(%d)" % (k, len(v["streams"])) for k, v in top))
print("产物 out/domains.json 已通过 Schema 校验")
conn.close()