#!/usr/bin/env python3
"""CNStream 采集器（bootstrap）：清单 -> 条目 -> 去重流 -> 域名/接口表。

支持 kind: m3u / txt / json（radio-browser、maccms 接口表）/ tvbox（配置）
红线过滤：内网、组播 239.*、rtp/udp/igmp 一律不入 stream；VOD 只存接口元信息。
产物：data/state.db、out/domains.json、out/streams.private.json、docs/recon-<date>.md
跑法：python scripts/collect.py
"""
import hashlib
import json
import os
import pathlib
import re
import sqlite3
import sys
import time
from collections import Counter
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
DATE = datetime.now(TZ).strftime("%Y-%m-%d")

TOKEN_KEYS = {"token", "sign", "expires", "auth", "key", "wssecret", "wstime", "t", "ts"}
PRIVATE_HOST = re.compile(r"^(127\.|0\.0\.0\.0$|10\.|100\.64\.|172\.(1[6-9]|2\d|3[01])\.|192\.168\.|239\.|169\.254\.|\[?::1\]?$)")
BAD_SCHEME = re.compile(r"^(rtp|udp|igmp)://", re.I)
ADULT = re.compile(r"NSFW|成人|色情|福利|约炮|18\+|🔞", re.I)
CJK = re.compile(r"[\u4e00-\u9fff]")
FOREIGN = re.compile(
    r"美国|美國|英国|英國|日本|韩国|韓國|俄罗斯|俄羅斯|法国|法國|德国|德國|印度|越南|泰国|泰國|"
    r"新加坡|马来西亚|馬來西亞|印尼|菲律宾|菲律賓|澳大利亚|澳洲|加拿大|巴西|阿拉伯|以色列|土耳其|"
    r"欧洲|歐洲|美洲|非洲|意大利|西班牙|荷兰|荷蘭|瑞典|瑞士|波兰|波蘭|葡萄牙|希腊|希臘|埃及|南非|"
    r"墨西哥|阿根廷|VOA|BBC|CNN|NHK|KBS|MBC|SBS|Discovery|HBO|Bloomberg|Al ?Jazeera|Deutsche|France ?24|Sky News", re.I)
CN_BRAND = re.compile(r"CCTV|CGTN|CNR|CRI|China|中国|中央|新华", re.I)
HMT = re.compile(
    r"TVB|翡翠|明珠|无线|無線|香港|澳门|澳門|澳视|澳視|澳广|澳廣|台湾|台灣|中视|中視|华视|華視|"
    r"台视|台視|民视|民視|中天|东森|東森|三立|年代|非凡|公视|公視|客家|原民|大爱|大愛|Now ?TV|"
    r"凤凰|鳳凰|澳亚|澳亞|莲花|蓮花|美亚|美亞|亚洲电视|亞洲電視", re.I)
PROVINCE = re.compile(
    r"北京|天津|河北|山西|内蒙古|辽宁|吉林|黑龙江|上海|江苏|浙江|安徽|福建|江西|山东|河南|湖北|"
    r"湖南|广东|广西|海南|重庆|四川|贵州|云南|西藏|陕西|甘肃|青海|宁夏|新疆|石家庄|太原|沈阳|"
    r"哈尔滨|南京|杭州|合肥|福州|南昌|济南|郑州|武汉|长沙|广州|南宁|海口|成都|贵阳|昆明|西安|"
    r"兰州|西宁|银川|乌鲁木齐|深圳|青岛|大连|宁波|厦门|苏州|无锡")
CJK_HOST_TLD = (".cn", ".com.cn", ".hk", ".tw", ".mo")
FOREIGN_EN = re.compile(
    r"\b(BBC|CNN|NHK|KBS|MBC|SBS|ABC|CBS|NBC|FOX|ESPN|HBO|Bloomberg|Discovery|Netflix|Disney|"
    r"Al ?Jazeera|France ?24|Deutsche|Sky News|RT|VOA|NHK World|Cartoon Network|National Geographic)\b", re.I)
# 中国清单源：条目默认算国内（中文台名/拼音/英文台名都在内），只排除明确的境外台
GLOBAL_SOURCES = {"community-fanmingming-radio-index", "community-radio-browser-cn"}


def domestic(name, host, source_id=""):
    n = name or ""
    if FOREIGN.search(n) or FOREIGN_EN.search(n):
        return False
    if source_id in GLOBAL_SOURCES:
        return bool(HMT.search(n) or CN_BRAND.search(n) or CJK.search(n) or host.endswith(CJK_HOST_TLD))
    return True
def scope_of(name, host):
    n = name or ""
    if HMT.search(n) or host.endswith((".hk", ".tw", ".mo")):
        return "hmt"
    if PROVINCE.search(n):
        return "province"
    return "national"

tax = yaml.safe_load((ROOT / "catalog/taxonomy.yaml").read_text(encoding="utf-8"))
settings = yaml.safe_load((ROOT / "config/settings.yaml").read_text(encoding="utf-8"))
catalog = yaml.safe_load((ROOT / "catalog/sources.yaml").read_text(encoding="utf-8"))

_wl = yaml.safe_load((ROOT / "catalog/official-domains.yaml").read_text(encoding="utf-8"))
OFFICIAL_DOMAINS = [(d["domain"], d.get("level", "unknown")) for d in _wl["domains"]]


def is_official(host):
    for d, _lvl in OFFICIAL_DOMAINS:
        if host == d or host.endswith("." + d):
            return True
    return False

quality_of = [(r"8k", "uhd8k"), (r"4k", "uhd4k"), (r"1080", "fhd"), (r"720", "hd"), (r"576|540", "sd")]


def norm_url(raw):
    raw = (raw or "").strip().strip('"').strip("'")
    if not raw:
        return None
    if BAD_SCHEME.match(raw):
        return None
    sp = urlsplit(raw)
    scheme = (sp.scheme or "").lower()
    host = (sp.hostname or "").lower().rstrip(".")
    if not host:
        return None
    if scheme not in ("http", "https", "rtmp", "rtsp"):
        return None
    if ":" in host:  # IPv6 字面量
        import ipaddress
        try:
            ip = ipaddress.ip_address(host)
        except ValueError:
            return None
        if ip.is_private or ip.is_loopback or ip.is_link_local or ip.is_multicast or ip.is_reserved:
            return None
    else:
        try:
            host = host.encode("idna").decode("ascii")
        except UnicodeError:
            return None
        if PRIVATE_HOST.search(host):
            return None
    path = sp.path or "/"
    if re.search(r"239\.|/rtp/|/udp/", path + "?" + sp.query, re.I):
        return None
    try:
        port = sp.port
    except ValueError:
        return None
    default = (scheme == "http" and port in (None, 80)) or (scheme == "https" and port in (None, 443))
    default = default or (scheme in ("rtmp", "rtsp") and port is None)
    shown = "[%s]" % host if ":" in host else host
    host_net = shown if default else "%s:%d" % (shown, port)
    pairs = [(k, v) for k, v in parse_qsl(sp.query, keep_blank_values=True) if k.lower() not in TOKEN_KEYS]
    pairs.sort()
    query = urlencode(pairs)
    path = sp.path or "/"
    key = hashlib.sha1(("%s|%s|%s|%s" % (scheme, host_net, path, query)).encode()).hexdigest()[:16]
    return dict(key=key, scheme=scheme, host=host_net, domain=host, path=path, query=query,
                url_norm=urlunsplit((scheme, host_net, path, query, "")), url_raw=raw)


def classify(name, url, group):
    tags, fields = set(), {}
    for g, vals in (tax.get("group_alias") or {}).items():
        if group and g in str(group):
            tags.update(vals)
    for rule in tax.get("rules") or []:
        when = rule.get("when") or {}
        hit = True
        if when.get("name_regex"):
            hit = hit and bool(re.search(when["name_regex"], name or ""))
        if when.get("url_regex"):
            hit = hit and bool(re.search(when["url_regex"], url or ""))
        if hit:
            tags.update(rule.get("add") or [])
            for k, v in (rule.get("set") or {}).items():
                fields.setdefault(k, v)
    if not tags:
        tags.add("category/unknown")
    quality = "unknown"
    for pat, val in quality_of:
        if re.search(pat, name or "", re.I):
            quality = val
            break
    return sorted(tags), fields, quality


def parse_m3u(text):
    out, cur = [], None
    for line in text.splitlines():
        s = line.strip()
        if not s:
            continue
        if s.startswith("#EXTINF"):
            attrs = dict(re.findall(r'([\w-]+)="([^"]*)"', s))
            name = s.split(",", 1)[1].strip() if "," in s else ""
            cur = {"name": name, "url": None, "group": attrs.get("group-title"),
                   "tvg_id": attrs.get("tvg-id"), "extinf": s}
            out.append(cur)
        elif s.startswith("#"):
            continue
        elif out and out[-1]["url"] is None:
            out[-1]["url"] = s
    return [i for i in out if i.get("url")]



def parse_migu_m3u(text):
    """咪咕轮播：清单里是 gslbserv.itv.cmvideo.cn 的地址，302 目标 heidong 已下线，
    换成 cache.ott.fifalive.itv.cmvideo.cn 后 200。技法来源 bowin6699/migu-live（MIT）。"""
    src_host = "gslbserv.itv.cmvideo.cn"
    cdn_host = "cache.ott.fifalive.itv.cmvideo.cn"
    out = parse_m3u(text)
    cli = httpx.Client(timeout=12, follow_redirects=False, trust_env=True,
                       headers={"User-Agent": "okhttp/3.12.0"})
    for e in out:
        u = e.get("url") or ""
        if src_host not in u:
            continue
        try:
            r = cli.get(u)
            loc = r.headers.get("location") or ""
            if not loc:
                e["url"] = None
                continue
            sp = urlsplit(loc)
            e["url"] = "http://%s%s%s" % (cdn_host, sp.path, ("?" + sp.query) if sp.query else "")
        except Exception:  # noqa: BLE001
            e["url"] = None
        # 频道名去掉运营商后缀，便于与锚点匹配
        nm = (e.get("name") or "").replace("「移动」", "").replace("「咪咕」", "").strip()
        if nm:
            e["name"] = nm
    return [i for i in out if i.get("url")]


def parse_txt(text):
    out, group = [], None
    for line in text.splitlines():
        s = line.strip()
        if not s or s.startswith("#"):
            continue
        if "#genre#" in s:
            group = s.split(",#genre#")[0].rstrip(",").strip()
            continue
        if "," in s:
            name, _, url = s.partition(",")
        else:
            name, url = "", s
        url = url.strip()
        if url.lower().startswith(("http://", "https://", "rtmp://", "rtsp://", "rtp://", "udp://")):
            out.append({"name": name.strip(), "url": url, "group": group, "tvg_id": None, "extinf": None})
    return out


def parse_radio_browser(text):
    out = []
    for st in json.loads(text):
        out.append({"name": (st.get("name") or "").strip(), "url": st.get("url_resolved") or st.get("url"),
                    "group": (st.get("tags") or "").split(",")[0] or None, "tvg_id": None, "extinf": None})
    return [i for i in out if i.get("url")]


def parse_api_list(text):
    """maccms 接口表：list.json 是数组，sources.json 是 {sources:[...]}。"""
    data = json.loads(text)
    items = data if isinstance(data, list) else data.get("sources") or data.get("items") or []
    out = []
    for it in items:
        url = it.get("url") or it.get("api") or it.get("baseUrl") or ""
        if not url:
            continue
        out.append({"name": it.get("name") or it.get("id") or url, "url": url, "group": it.get("group"), "extinf": None, "tvg_id": None})
    return out


def parse_api_catalog(text):
    """通用目录解析：递归找带 maccms 接口的站点对象，不依赖固定结构。"""
    out, seen = [], set()

    def walk(o):
        if isinstance(o, dict):
            name = o.get("name") or o.get("title") or o.get("site") or ""
            for v in o.values():
                if isinstance(v, str) and re.search(r"/api\.php/provide/vod", v, re.I):
                    api = v.split("?")[0].rstrip("/")
                    if api.lower() not in seen:
                        seen.add(api.lower())
                        out.append({"name": name or api, "url": api, "group": o.get("group")})
                    break
            for v in o.values():
                walk(v)
        elif isinstance(o, list):
            for v in o:
                walk(v)

    walk(json.loads(text))
    return out


def parse_tvbox(text):
    data = json.loads(text)
    lists = [{"name": l.get("name") or "lives", "url": l.get("url")}
             for l in (data.get("lives") or []) if l.get("url")]
    apis = []
    for site in data.get("sites") or []:
        api = site.get("api") or ""
        if re.search(r"/api\.php/provide/vod", api, re.I):
            apis.append({"name": site.get("name") or api, "url": api, "group": None})
    return lists, apis


PARSERS = {"m3u": parse_m3u, "txt": parse_txt}

db = ROOT / "data/state.db"
db.parent.mkdir(parents=True, exist_ok=True)
if db.exists():
    db.unlink()
conn = sqlite3.connect(db)
conn.executescript((ROOT / "data/schema.sql").read_text(encoding="utf-8"))
conn.execute("INSERT INTO run(run_id,started_at,node,egress_region,code_version,stats) VALUES(?,?,?,?,?,?)",
             (RUN_ID, NOW, "DEV-4090X2", "overseas", "collect-0.2", "{}"))

streams, domains, vod_sites, sources_seen = {}, {}, {}, set()
tag_counter, proto_counter, per_source = Counter(), Counter(), []
candidates, dropped = [], Counter()
os.environ["NO_PROXY"] = "localhost,127.0.0.1"
cache_root = ROOT / "cache" / RUN_ID


def upsert_source(src, generated=False, enabled=None):
    conn.execute(
        "INSERT INTO source(source_id,name,url,type,kind,origin,priority,license,robots,enabled,scope_hint,"
        "expect_format,added_at,note) VALUES(?,?,?,?,?,?,?,?,?,?,?,?,?,?) ON CONFLICT(source_id) DO NOTHING",
        (src["source_id"], src["name"], src["url"], src["type"], src["kind"], src["origin"], src["priority"],
         src.get("license", "unknown"), src.get("robots", "respect"),
         src.get("enabled", 0) if enabled is None else enabled,
         src.get("scope_hint"), src.get("expect_format"), NOW, src.get("note")))


def add_stream(entry, src_type, src_id):
    n = norm_url(entry.get("url"))
    if n is None:
        raw = (entry.get("url") or "").strip()
        if BAD_SCHEME.match(raw):
            kind = "multicast-scheme"
        elif re.search(r"239\.|/rtp/|/udp/", raw):
            kind = "multicast-path"
        else:
            kind = "private-or-invalid"
        dropped[kind] += 1
        return False
    if not domestic(entry.get("name"), n["domain"], src_id):
        dropped["overseas"] += 1
        return False
    scope = scope_of(entry.get("name"), n["domain"])
    tags, fields, quality = classify(entry.get("name"), n["url_raw"], entry.get("group"))
    protocol = fields.get("protocol", "unknown")
    official = 1 if is_official(n["domain"]) else 0
    rank = 1 if official else 4
    st = streams.get(n["key"])
    if st is None:
        streams[n["key"]] = dict(n, type=src_type, scope=scope, protocol=protocol, quality=quality, tags=tags,
                                 official=official, sources=[src_id])
        conn.execute("INSERT INTO stream(stream_key,url_norm,url_example,scheme,host,domain,path,query_norm,"
                     "type,scope,protocol,quality,tags,origin_rank,official_corroborated,first_seen,last_seen,last_ok_at) "
                     "VALUES(?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?)",
                     (n["key"], n["url_norm"], n["url_raw"], n["scheme"], n["host"], n["domain"], n["path"],
                      n["query"], src_type, scope, protocol, quality, json.dumps(tags), rank, official, NOW, NOW, NOW))
    else:
        st["sources"].append(src_id)
        st["tags"] = sorted(set(st["tags"]) | set(tags))
        st["official"] = max(st.get("official", 0), official)
        conn.execute("UPDATE stream SET last_seen=?, last_ok_at=?, official_corroborated=MAX(official_corroborated,?), "
                     "origin_rank=MIN(origin_rank,?) WHERE stream_key=?", (NOW, NOW, official, rank, n["key"]))
    conn.execute("INSERT INTO stream_source(stream_key,source_id,first_seen,last_seen,last_ok_at,entry_count) "
                 "VALUES(?,?,?,?,?,1) ON CONFLICT(stream_key,source_id) DO UPDATE SET "
                 "last_seen=excluded.last_seen, last_ok_at=excluded.last_ok_at, entry_count=entry_count+1",
                 (n["key"], src_id, NOW, NOW, NOW))
    d = domains.setdefault(n["domain"], {"streams": set(), "sources": set()})
    d["streams"].add(n["key"])
    d["sources"].add(src_id)
    tag_counter.update(tags)
    proto_counter[protocol] += 1
    return True


def add_vod_api(name, api, src_id, group=None):
    if not re.search(r"/api\.php/provide/vod", api or "", re.I):
        dropped["vod-not-maccms"] += 1
        return False
    n = norm_url(api)
    if n is None:
        dropped["vod-bad-url"] += 1
        return False
    if ADULT.search(name or "") or ADULT.search(group or ""):
        dropped["vod-adult"] += 1
        return False
    base = api.rstrip("/")
    key = hashlib.sha1(base.lower().encode()).hexdigest()[:8]
    sid = "vod-" + key
    if sid in sources_seen:
        return False
    sources_seen.add(sid)
    upsert_source({"source_id": sid, "name": (name or base)[:80], "url": base, "type": "vod", "kind": "maccms",
                   "origin": "commercial", "priority": "p3", "license": "unknown", "enabled": 0,
                   "note": "经社区清单发现的 maccms 接口；只收元信息"}, enabled=0)
    conn.execute("INSERT INTO vod_site(source_id,api_base,checked_at,last_ok_at,status,note) "
                 "VALUES(?,?,NULL,NULL,NULL,?)", (sid, base, "source=" + src_id))
    d = domains.setdefault(n["domain"], {"streams": set(), "sources": set()})
    d["sources"].add(sid)
    vod_sites[sid] = {"name": name, "api": base, "domain": n["domain"]}
    return True


client = httpx.Client(timeout=10, follow_redirects=True, trust_env=True,
                      headers={"User-Agent": settings["fetch"]["user_agent"]})

for src in catalog["sources"]:
    if not src.get("enabled"):
        continue
    upsert_source(src)
    t0 = time.perf_counter()
    text, status, http_status, err = "", "timeout", None, None
    for attempt in range(3):
        try:
            r = client.get(src["url"])
            text = r.text
            status = "ok" if r.status_code == 200 else "http_error"
            http_status, err = r.status_code, None
            break
        except Exception as exc:  # noqa: BLE001
            err = type(exc).__name__
            time.sleep(1 + attempt * 2)
    ttfb = int((time.perf_counter() - t0) * 1000)
    cache_dir = cache_root / src["source_id"]
    cache_dir.mkdir(parents=True, exist_ok=True)
    raw_path = None
    if status == "ok":
        raw_path = cache_dir / "raw.txt"
        raw_path.write_text(text, encoding="utf-8")
        (cache_dir / "meta.json").write_text(json.dumps(
            {"source_id": src["source_id"], "url": src["url"], "status": status, "http_status": http_status,
             "bytes": len(text.encode()), "sha256": hashlib.sha256(text.encode()).hexdigest(), "fetched_at": NOW},
            ensure_ascii=False, indent=1), encoding="utf-8")
    conn.execute("INSERT OR REPLACE INTO fetch(run_id,source_id,status,http_status,bytes,sha256,raw_path,ttfb_ms,"
                 "fetched_at,error_note) VALUES(?,?,?,?,?,?,?,?,?,?)",
                 (RUN_ID, src["source_id"], status, http_status, len(text.encode()),
                  hashlib.sha256(text.encode()).hexdigest(), str(raw_path) if raw_path else None,
                  ttfb, NOW, err))
    row = {"source": src["source_id"], "type": src["type"], "kind": src["kind"], "status": status,
           "bytes": len(text.encode()), "http": http_status, "ms": ttfb, "entries": 0, "kept": 0,
           "dropped": 0, "apis": 0, "lists": 0}
    if status != "ok":
        per_source.append(row)
        print("%-34s %-8s %s" % (src["source_id"], status, err or http_status), flush=True)
        continue
    try:
        if src["type"] == "vod":
            apis = parse_api_catalog(text) if src.get("expect_format") == "api-catalog" else (parse_api_list(text) or parse_api_catalog(text))
            row["entries"] = len(apis)
            for it in apis:
                if add_vod_api(it["name"], it["url"], src["source_id"], it.get("group")):
                    row["apis"] += 1
        elif src["kind"] == "tvbox":
            lists, apis = parse_tvbox(text)
            row["lists"] = len(lists)
            row["apis"] = len(apis)
            for l in lists:
                sid = "cand-" + hashlib.sha1((l["url"] or "").encode()).hexdigest()[:8]
                if sid in sources_seen:
                    continue
                sources_seen.add(sid)
                upsert_source({"source_id": sid, "name": (l.get("name") or sid)[:60], "url": l["url"],
                               "type": "iptv", "kind": "m3u" if ".m3u" in l["url"] else "txt",
                               "origin": "community", "priority": "p3", "license": "unknown", "enabled": 0,
                               "note": "TVBox 配置发现的候选清单"}, enabled=0)
                candidates.append({"source_id": sid, "name": l.get("name"), "url": l["url"]})
            for a in apis:
                if add_vod_api(a["name"], a["url"], src["source_id"]):
                    row["apis"] += 1
        else:
            if src["kind"] == "m3u" and "gslbserv.itv.cmvideo.cn" in text:
                parser = parse_migu_m3u
            else:
                parser = parse_radio_browser if "radio-browser" in src["url"] else PARSERS[src["kind"]]
            entries = parser(text)
            row["entries"] = len(entries)
            before = len(streams)
            drop0 = dict(dropped)
            for seq, e in enumerate(entries):
                entry_id = hashlib.sha1(("%s|%s|%d" % (src["source_id"], RUN_ID, seq)).encode()).hexdigest()[:16]
                tags, _, _ = classify(e.get("name"), e.get("url"), e.get("group"))
                conn.execute("INSERT OR IGNORE INTO entry(entry_id,run_id,source_id,seq,name,url_raw,group_declared,"
                             "tvg_id,extinf,tags,created_at) VALUES(?,?,?,?,?,?,?,?,?,?,?)",
                             (entry_id, RUN_ID, src["source_id"], seq, e.get("name"), e.get("url"),
                              e.get("group"), e.get("tvg_id"), e.get("extinf"), json.dumps(tags), NOW))
                if add_stream(e, src["type"], src["source_id"]):
                    pass
            row["kept"] = len(streams) - before
            row["dropped"] = sum(v - drop0.get(k, 0) for k, v in dropped.items())
    except Exception as exc:  # noqa: BLE001
        status = "parse_error"
        row["status"] = status
        row["error"] = type(exc).__name__
        print("%-34s parse_error %s" % (src["source_id"], exc), flush=True)
    conn.execute("UPDATE source SET last_fetch_at=?, last_status=? WHERE source_id=?",
                 (NOW, row["status"], src["source_id"]))
    if row.get("entries", 0) > 0:
        conn.execute("UPDATE source SET last_ok_at=? WHERE source_id=?", (NOW, src["source_id"]))
    per_source.append(row)
    conn.commit()
    print("%-34s %-8s %6d B  %5d ms  条目 %5d  新增流 %5d  API %4d" % (
        src["source_id"], status, row["bytes"], ttfb, row["entries"], row["kept"], row["apis"]), flush=True)

extra_vod = ROOT / "catalog/extra-vod-apis.json"
if extra_vod.exists():
    for api in json.loads(extra_vod.read_text(encoding="utf-8")).get("apis", []):
        add_vod_api("converted-api", api, "converter")

off_file = ROOT / "catalog/official-streams.json"
if off_file.exists():
    off_doc = json.loads(off_file.read_text(encoding="utf-8"))
    for rec in off_doc.get("streams", []):
        sid = "official-" + rec["site_id"]
        upsert_source({"source_id": sid, "name": rec.get("site_name") or sid, "url": rec.get("page") or rec["url"],
                       "type": rec.get("type", "iptv"), "kind": "html", "origin": "official", "priority": "p1",
                       "license": "unknown", "enabled": 0, "note": "官方入口侦察发现；%s" % rec.get("evidence", "")},
                      enabled=0)
        add_stream({"name": rec.get("name"), "url": rec["url"], "group": None, "tvg_id": rec.get("tvg_id")},
                   rec.get("type", "iptv"), sid)

for dom, d in domains.items():
    off = 1 if is_official(dom) else 0
    conn.execute("INSERT INTO domain(domain,first_seen,last_seen,status,status_changed_at,official,stream_count,"
                 "source_count) VALUES(?,?,?,'active',?,?,?,?)",
                 (dom, NOW, NOW, NOW, off, len(d["streams"]), len(d["sources"])))

stats = {"sources": len(per_source), "entries": sum(r["entries"] for r in per_source),
         "streams": len(streams), "domains": len(domains), "vod_sites": len(vod_sites),
         "candidate_lists": len(candidates), "dropped": dict(dropped)}
conn.execute("UPDATE run SET finished_at=?, stats=? WHERE run_id=?", (NOW, json.dumps(stats, ensure_ascii=False), RUN_ID))
conn.commit()

out = ROOT / "out"
out.mkdir(exist_ok=True)
domains_doc = {"schema": "cnstream/domains/v1", "generatedAt": NOW, "runId": RUN_ID, "egressRegion": "overseas",
               "thresholds": {"suspectAfterDays": 7, "deadAfterDays": 14, "authoritativeRegion": "cn"},
               "domains": [{"domain": k, "status": "active", "statusChangedAt": NOW, "lastOkAt": None,
                            "lastFailAt": None, "failStreakDays": 0, "official": False, "orgGuess": None,
                            "streamCount": len(v["streams"]), "sourceCount": len(v["sources"]),
                            "blacklistReason": None}
                           for k, v in sorted(domains.items(), key=lambda kv: -len(kv[1]["streams"]))]}
(out / "domains.json").write_text(json.dumps(domains_doc, ensure_ascii=False, indent=1), encoding="utf-8")
jsonschema.validate(domains_doc, json.loads((ROOT / "schemas/domains.schema.json").read_text(encoding="utf-8")))

private_doc = {
    "schema": "cnstream/private/v1", "generatedAt": NOW, "runId": RUN_ID, "egressRegion": "overseas",
    "counts": {"sources": len(per_source), "entries": stats["entries"], "streams": len(streams),
               "domains": len(domains), "mappedChannels": 0},
    "sources": [{"sourceId": r["source"], "name": r["source"], "type": r["type"], "origin": "community",
                 "priority": "p3", "entryCount": r.get("entries", 0), "fetchStatus": r["status"]} for r in per_source][:200],
    "channels": [],
    "streams": [{"streamKey": k, "url": v["url_raw"], "type": v["type"], "scope": v["scope"], "protocol": v["protocol"],
                 "codec": "unknown", "quality": v["quality"], "tags": v["tags"], "domain": v["domain"],
                 "domainStatus": "active", "officialCorroborated": False, "sources": sorted(set(v["sources"])),
                 "firstSeen": NOW, "lastSeen": NOW} for k, v in streams.items()],
    "domains": [{"domain": k, "status": "active", "streamCount": len(v["streams"]),
                 "failStreakDays": 0, "lastOkAt": None, "blacklisted": False}
                for k, v in sorted(domains.items(), key=lambda kv: -len(kv[1]["streams"]))],
}
(out / "streams.private.json").write_text(json.dumps(private_doc, ensure_ascii=False, indent=1), encoding="utf-8")
jsonschema.validate(private_doc, json.loads((ROOT / "schemas/streams-private.schema.json").read_text(encoding="utf-8")))

print("\n--- 汇总 ---")
print(json.dumps(stats, ensure_ascii=False, indent=1))
print("标签 top:", ", ".join("%s=%d" % kv for kv in tag_counter.most_common(12)))
print("协议:", ", ".join("%s=%d" % kv for kv in proto_counter.most_common(8)))
print("域名 top:", ", ".join("%s(%d)" % (k, len(v["streams"])) for k, v in
                             sorted(domains.items(), key=lambda kv: -len(kv[1]["streams"]))[:8]))
print("\n--- 逐源 ---")
for r in per_source:
    print("%-34s %-10s 条目 %5d  新增 %5d  丢弃 %5d  API %4d" % (
        r["source"], r["status"], r.get("entries", 0), r.get("kept", 0), r.get("dropped", 0), r.get("apis", 0)))
conn.close()