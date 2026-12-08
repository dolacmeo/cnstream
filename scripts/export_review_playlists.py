#!/usr/bin/env python3
"""为未映射的直播源导出两个 PotPlayer 可播的 M3U：锚点缺口清单、待人工确认清单。

两个清单对应 docs/mapping.md §4 的两类落选：

- `supplement.m3u`：锚点里没有这个频道（县级台、长尾专业频道），自动规则再准也匹配不到，
  需要靠补充锚点或在本地挂补充表解决。
- `manual-review.m3u`：疑似锚点里已有的频道，但写法超出了自动规则的边界，或被我刻意
  拒掉了（前缀指向别的省市、剩余名是通用类型词）。每条注释里给出最接近的锚点频道，
  逐个点开看一眼就能判断该不该并入。

每条取该名称下最优的一路流：探测可用 > 分辨率高 > 来源优先级高。

用法：
    python scripts/export_review_playlists.py
    python scripts/export_review_playlists.py --out out/review --media tv
"""
import argparse
import base64
import hashlib
import hmac
import json
import os
import re
import sqlite3
import sys
import time
import unicodedata
from collections import defaultdict
from pathlib import Path

try:
    sys.stdout.reconfigure(encoding="utf-8", errors="replace")
    sys.stderr.reconfigure(encoding="utf-8", errors="replace")
except (AttributeError, ValueError):
    pass

ROOT = Path(__file__).resolve().parent.parent

# 与 server/crates/core/src/anchor.rs 保持一致
NOISE = ["超高清", "uhd", "高清", "hd", "频道", "综合", "电视台", "高码", "标清", "普清", "超清",
         "ipv6", "itv", "pdtv", "咪咕", "北联", "东联", "斯特", "电信", "联通", "移动", "直播"]
FREQ = re.compile(r"(?i)(fm|am)\s*\d+(\.\d+)?|\d+(\.\d+)?\s*(mhz|khz)|(fm|am)$")
BITRATE = re.compile(r"(?i)\d+(\.\d+)?\s*([mk])(\d{3,4})?(hevc|h265|h264|avc)?$")
RESOLUTION = re.compile(r"(?i)\d{3,4}[pi]$")
CODEC = re.compile(r"(?i)(hevc|h265|h264|avc)$")
VOD = re.compile(r"电影|影院|剧场|电视剧|连续剧|动漫|点播|回看|试看|测试|广告|购物|优选|旗舰|直播回看")
FOREIGN = re.compile(r"^[\x00-\x7f]+$|BBC|CNN|VOA|NPR|ESPN|MSNBC|CNBC|Radio")

# 直播平台房间、少儿动画、内容分类频道，不是电视频道。它们的来源是 TVBox 配置里的
# 斗鱼/虎牙/B 站分区，名字形如「-懒猪 少年包青黑之旅」「Peppa Pig」。
ROOM_SOURCE = re.compile(r"^cand-")
ROOM_GROUP = re.compile(r"虎牙|哔哩|bilibili|youtube|埋堆堆|一起看|轮播|抖音|魅力中国|探索频道|动物世界|景区频道|美食频道", re.I)
# 真实频道的名字以类型词收尾（新郑新闻、文成综合频道、临泉新闻频道），房间名不会。
CHANNEL_TAIL = re.compile(
    r"(综合|频道|卫视|新闻|影视|生活|都市|公共|经济|科教|教育|文艺|体育|少儿|购物|纪录|纪实|"
    r"文化|旅游|交通|音乐|戏曲|法制|法治|农业|农村|民生|党建|政务|健康|时尚|财经|综艺|剧场|"
    r"电影|动漫|游戏|广播|之声|频率|电视台|tv)$"
)


def tvg_name_of(extinf):
    """EXTINF 里的 tvg-name；清单常把真名放这里、显示名写简称。"""
    if not extinf:
        return None
    m = re.search(r'tvg-name="([^"]*)"', extinf)
    return (m.group(1).strip() or None) if m else None


def key_of(name: str, extinf) -> str:
    """优先用 tvg-name 归一化，回落到显示名——两者都试，取能对上的那个由调用方决定。"""
    return normalize(name)


# 与 server/crates/core/src/anchor.rs 的 split_place_genre 同一套词表
_STRUCT = ("电视台", "频道", "台")
_GENRE = ("新闻", "综合", "公共", "影视", "生活", "都市", "经济", "科教", "教育", "文艺", "民生",
          "文旅", "体育", "少儿", "购物", "纪录", "纪实", "文化", "旅游", "交通", "音乐", "戏曲",
          "法制", "法治", "农业", "农村", "党建", "政务", "健康", "时尚", "财经", "综艺", "剧场",
          "电影", "动漫", "游戏", "广播", "资讯", "社会")


def place_of(name: str) -> str:
    """拆出频道名里的地名部分（三明新闻综合 -> 三明）。"""
    s = re.sub(r"[（(【\[].*?[)）】\]]", "", name).strip()
    s = re.sub(r"^[0-9]+", "", s)
    s = re.sub(r"^.*?[｜|]", "", s)  # 广东｜深圳卫视 -> 深圳卫视
    changed = True
    while changed:
        changed = False
        for word in _STRUCT + tuple(sorted(_GENRE, key=len, reverse=True)):
            if s.endswith(word) and len(s) > len(word):
                s = s[: -len(word)]
                changed = True
                break
    return s


# ---- 广电总局名录（cnrtinfos 仓库自带）-------------------------------------
# 锚点只覆盖到地市级，县级台不在 channels 里；但 cnrtinfos 的 data/cnnrta/<月>.json
# 保存了总局县级持牌机构名录，用它验证一个缺口频道是不是真实存在的台。
NRTA_DEFAULT = Path(r"C:\Projects\cnrtinfos\data\cnnrta")


def load_nrta_dir(path: Path):
    """返回 (县级地名 -> 机构, 地市名集合)。目录里取最新月份。"""
    if path is None:
        return {}, set()
    if path.is_dir():
        months = sorted(p.stem for p in path.glob("*.json"))
        if not months:
            return {}, set()
        path = path / (months[-1] + ".json")
    if not path.is_file():
        return {}, set()
    doc = json.loads(path.read_text(encoding="utf-8"))
    county = {}
    for item in doc.get("county") or []:
        name = item.get("name", "")
        base = name.split("（")[0]
        for suffix in ("融媒体中心", "广播电视台", "电视台", "人民广播电台", "广播电台", "广播电视局", "报社"):
            if base.endswith(suffix):
                base = base[: -len(suffix)]
                break
        base = re.sub(r"^.*?(省|自治区)", "", base)
        base = re.sub(r"(市|县|区|旗|盟|自治州|地区|州)$", "", base)
        if len(base) >= 2:
            county.setdefault(base, item)
    prefectures = set()
    for item in doc.get("prefecture") or []:
        name = item.get("name", "")
        name = re.sub(r"(市|自治州|地区|盟|州)$", "", name)
        if len(name) >= 2:
            prefectures.add(name)
    return county, prefectures


def nrta_lookup(place: str, county: dict, prefectures: set):
    """前缀严格匹配：地名必须以县级机构地名开头（上虞新商都 ≠ 内蒙古商都）。"""
    if place in county:
        return "county", county[place]
    for token, item in county.items():
        if place.startswith(token):
            return "county", item
    for token in prefectures:
        if place == token or place.startswith(token):
            return "prefecture", None
    return None, None


def looks_like_channel(name: str) -> bool:
    """粗判一个未映射的名字像不像电视频道，用来把直播间/动画片从补充清单里剔掉。"""
    n = name.strip()
    return bool(n) and len(n) <= 16 and bool(CHANNEL_TAIL.search(n))


def strip_bitrate(s: str) -> str:
    """去掉尾部码率标记，但保留 4K / 8K 频道名（与 anchor.rs 的 strip_bitrate 同规则）。"""
    m = BITRATE.search(s)
    if not m:
        return s
    if m.group(2).lower() == "k" and not m.group(3) and not m.group(4):
        return s
    return s[: m.start()]


def normalize(name: str) -> str:
    s = unicodedata.normalize("NFKC", name).lower()
    out, depth = [], 0
    for c in s:
        if c in "([{【「（":
            depth += 1
        elif c in ")]}】」）":
            depth = max(0, depth - 1)
        elif depth == 0:
            out.append(c)
    s = "".join(out)
    s = strip_bitrate(s)
    s = RESOLUTION.sub("", s)
    s = CODEC.sub("", s)
    for c in [" ", "\t", "-", "—", "–", "_", "·", "•", ".", "|", "｜"]:
        s = s.replace(c, "")
    s = s.replace("中央电视台", "cctv1").replace("plus", "+")
    folded, i, n = [], 0, len(s)
    while i < n:
        word = None
        if s.startswith("cctv", i):
            word = "cctv"
        elif s.startswith("cetv", i):
            word = "cetv"
        if word:
            j = i + len(word)
            while j < n and s[j] in "-_ ":
                j += 1
            k = j
            while k < n and s[k] == "0":
                k += 1
            if k > j and k < n and s[k].isdigit():
                folded.append(word + s[k])
                i = k + 1
                continue
        folded.append(s[i])
        i += 1
    s = "".join(folded)
    s = FREQ.sub("", s)
    for t in NOISE:
        s = s.replace(t, "")
    return s


# /p/{exp}/{sig}/{url}：与 server/crates/core/src/forward/sign.rs 同一算法
# （HMAC-SHA256(secret, "exp\n" + target) 取前 16 字节，base64url 无填充）。
_PCT_KEEP = b"-._~"


def proxy_url(base: str, secret: bytes, exp: int, target: str) -> str:
    mac = hmac.new(secret, ("%d\n%s" % (exp, target)).encode(), hashlib.sha256).digest()[:16]
    sig = base64.urlsafe_b64encode(mac).decode().rstrip("=")
    encoded = "".join(
        chr(b) if (48 <= b <= 57 or 65 <= b <= 90 or 97 <= b <= 122 or b in _PCT_KEEP) else "%%%02X" % b
        for b in target.encode()
    )
    return "%s/p/%d/%s/%s" % (base.rstrip("/"), exp, sig, encoded)


def load_secret(data: Path) -> bytes:
    env = os.environ.get("CNSTREAM_SECRET", "").strip()
    if env:
        return env.encode()
    text = (data / "secret.key").read_text(encoding="utf-8").strip()
    try:
        return bytes.fromhex(text)
    except ValueError:
        return text.encode()


def bigrams(t: str) -> set:
    return {t[i:i + 2] for i in range(len(t) - 1)} if len(t) > 1 else {t}


def similarity(a: str, b: str) -> float:
    A, B = bigrams(a), bigrams(b)
    return len(A & B) / max(1, len(A | B))


def load_anchor(path: Path):
    doc = json.loads(path.read_text(encoding="utf-8"))
    channels = doc["channels"]
    index = {}
    for ch in channels:
        for text in [ch["name"]] + list(ch.get("aliases") or []):
            key = normalize(text)
            if key:
                index.setdefault((ch["mediaType"], key), ch["id"])
    by_id = {c["id"]: c for c in channels}
    return channels, index, by_id


def best_streams(conn, run_id: str, source_type: str):
    """每个归一化名称下最优的一路流：(source_id, name_norm) -> (name, url, quality, ok)."""
    sql = """
        SELECT e.name, st.url_norm, COALESCE(p.ok, -1) AS ok, COALESCE(p.quality, 0) AS quality,
               COALESCE(s.priority, 'p4') AS prio, e.source_id, e.group_declared, e.extinf, e.stream_key
        FROM entry e
        JOIN source s ON s.source_id = e.source_id
        JOIN stream st ON st.stream_key = e.stream_key
        LEFT JOIN probe p ON p.stream_key = st.stream_key
        WHERE e.run_id = ? AND s.type = ?
    """
    rank = {"p1": 0, "p2": 1, "p3": 2, "p4": 3}
    best = {}
    sources = defaultdict(set)  # every source that lists this channel, not just the winner
    for name, url, ok, quality, prio, source_id, group, extinf, stream_key in conn.execute(sql, (run_id, source_type)):
        if not url or not url.lower().startswith(("http://", "https://")):
            continue
        if ROOM_SOURCE.match(source_id or ""):
            continue
        if group and ROOM_GROUP.search(group):
            continue
        key = key_of(name, extinf)
        if not key:
            continue
        sources[key].add(source_id or "")
        score = (ok, quality, -rank.get(prio, 3))
        if key not in best or score > best[key][0]:
            best[key] = (score, name.strip(), url, source_id or "", tvg_name_of(extinf), stream_key)
    # key -> (display name, url, sources that carry it, tvg-name seen, stream_key)
    return {k: (v[1], v[2], sources[k], v[4], v[5]) for k, v in best.items()}


def m3u_entry(name: str, url: str, group: str, comment: str = "") -> list:
    """group 里带媒体类型，播放器才会把电视和广播分成两个组而不是混在一起。"""
    safe = name.replace('"', "'")
    lines = []
    if comment:
        lines.append("# " + comment.lstrip("# ").strip())
    lines.append('#EXTINF:-1 tvg-name="%s" group-title="%s",%s' % (safe, group, safe))
    lines.append(url)
    return lines


def main() -> int:
    ap = argparse.ArgumentParser(description="导出未映射直播源的 PotPlayer 播放列表")
    ap.add_argument("--db", type=Path, default=ROOT / "data" / "state.db")
    ap.add_argument("--anchor", type=Path, default=ROOT / "config" / "anchor" / "cnrtinfos.json")
    ap.add_argument("--out", type=Path, default=ROOT / "out" / "review")
    ap.add_argument("--media", choices=["tv", "radio", "both"], default="tv",
                    help="默认只导电视；广播用 --media radio")
    ap.add_argument("--min-similarity", type=float, default=0.55, help="判定为「疑似锚点频道」的相似度下限")
    ap.add_argument("--nrta", type=Path, default=NRTA_DEFAULT,
                    help="广电总局名录目录或 json；用于核实县级台是否存在。传 none 关闭")
    ap.add_argument("--corroborate", action="store_true",
                    help="额外把「只有单一来源」的频道拆成单独文件；默认不拆——一个频道出现在一个清单里就是有效来源")
    ap.add_argument("--proxy", action="store_true",
                    help="地址改写成本服务 /p/ 转发链接（带来源自己的 Referer/UA，可播率显著更高）；需要服务在跑")
    ap.add_argument("--base", default="http://127.0.0.1:8931", help="--proxy 时的服务地址")
    ap.add_argument("--ttl", type=int, default=86400, help="--proxy 时签名有效期（秒）")
    args = ap.parse_args()

    secret = None
    exp = 0
    if args.proxy:
        secret = load_secret(args.data if hasattr(args, "data") else Path(args.db).parent)
        exp = int(time.time()) + args.ttl

    channels, index, by_id = load_anchor(args.anchor)
    nrta_path = None if str(args.nrta).lower() in ("none", "off", "-") else args.nrta
    county_dir, prefecture_dir = load_nrta_dir(nrta_path)
    if county_dir:
        print("总局名录：县级机构 %d 个，地市 %d 个" % (len(county_dir), len(prefecture_dir)))
    pools = {m: [(c["id"], normalize(c["name"])) for c in channels if c["mediaType"] == m]
             for m in ("tv", "radio")}
    conn = sqlite3.connect("file:%s?mode=ro" % str(args.db).replace("\\", "/"), uri=True)
    args.out.mkdir(parents=True, exist_ok=True)

    media_types = [("tv", "iptv"), ("radio", "radio")] if args.media == "both" else                   ([("tv", "iptv")] if args.media == "tv" else [("radio", "radio")])
    summary = []
    for media, source_type in media_types:
        run = conn.execute(
            "SELECT run_id FROM entry WHERE source_id IN (SELECT source_id FROM source WHERE type=?) "
            "ORDER BY rowid DESC LIMIT 1", (source_type,)).fetchone()
        if not run:
            continue
        run_id = run[0]
        streams = best_streams(conn, run_id, source_type)

        # 以数据库里的 stream_channel 为准：那是 map 跑完后的权威结果，
        # 在这里再实现一遍匹配规则只会和服务端慢慢漂移。
        mapped_streams = {k for (k,) in conn.execute(
            "SELECT DISTINCT stream_key FROM stream_channel WHERE media_type=?", (media,))}
        supplement, review, single, notfound = [], [], [], []
        for key, (name, url, sources, tvgn, stream_key) in streams.items():
            if stream_key and stream_key in mapped_streams:
                continue  # 已经对上锚点频道，不属于这两个清单
            if (media, key) in index:
                continue
            tvgn_key = normalize(tvgn) if tvgn else ""
            if tvgn_key and (media, tvgn_key) in index:
                continue
            pool = pools[media]
            best_cid, best_sim = None, 0.0
            for cid, cname in pool:
                s = max(similarity(key, cname), similarity(tvgn_key, cname) if tvgn_key else 0.0)
                if s > best_sim:
                    best_cid, best_sim = cid, s
            corroborated = len(sources) >= 2
            if best_sim >= args.min_similarity:
                target = by_id[best_cid]
                comment = "疑似锚点频道：%s（%s）相似度 %.2f%s" % (
                    target["name"], best_cid, best_sim,
                    "" if corroborated else "  ｜仅 %d 个来源" % len(sources))
                review.append((name, url, comment))
            elif VOD.search(key) or FOREIGN.search(key) or not looks_like_channel(name):
                continue  # 影视 / 境外 / 直播间，不属于「锚点缺口」
            else:
                place = place_of(name)
                kind, org = nrta_lookup(place, county_dir, prefecture_dir) if county_dir else (None, None)
                if kind == "county" and org:
                    note = "# 总局县级持牌：%s（%s）" % (org.get("name", ""), org.get("license", ""))
                    supplement.append((name, url, note))
                elif kind == "prefecture":
                    single.append((name, url, "# 地市台，锚点未登记这个频道"))
                elif corroborated or not args.corroborate:
                    notfound.append((name, url, "# 总局县级名录查无此机构"))
                else:
                    notfound.append((name, url, "# 仅 %s 一个来源" % sorted(sources)[0]))

        def emit(url: str) -> str:
            if not args.proxy:
                return url
            # /p/ 只放行 80/443/8080（60-forward.yaml 的 ports）；其它端口走直连，
            # 否则播放器拿到的是 403 forward_port_not_allowed。
            from urllib.parse import urlsplit
            parts = urlsplit(url)
            port = parts.port or (443 if parts.scheme == "https" else 80)
            return proxy_url(args.base, secret, exp, url) if port in (80, 443, 8080) else url

        if supplement:
            lines = ["#EXTM3U", "# %s —— 锚点里没有这些频道，已由广电总局县级名录核实，共 %d 条" % (media, len(supplement)), ""]
            for name, url, note in sorted(supplement):
                lines += m3u_entry(name, emit(url), "电视·县级台" if media == "tv" else "广播·县级台", note)
            (args.out / ("supplement-%s.m3u" % media)).write_text("\n".join(lines) + "\n", encoding="utf-8")
        if review:
            lines = ["#EXTM3U", "# %s —— 疑似锚点已有、需人工确认，共 %d 条" % (media, len(review)), ""]
            for name, url, comment in sorted(review):
                lines += m3u_entry(name, emit(url), "电视·待人工确认" if media == "tv" else "广播·待人工确认", comment)
            (args.out / ("manual-review-%s.m3u" % media)).write_text("\n".join(lines) + "\n", encoding="utf-8")
        if single:
            lines = ["#EXTM3U", "# %s —— 地名属于地市，但锚点没登记这个频道，共 %d 条" % (media, len(single)), ""]
            for name, url, comment in sorted(single):
                lines += m3u_entry(name, emit(url), "电视·地市未登记" if media == "tv" else "广播·地市未登记", comment)
            (args.out / ("prefecture-only-%s.m3u" % media)).write_text("\n".join(lines) + "\n", encoding="utf-8")
        if notfound:
            lines = ["#EXTM3U", "# %s —— 广电总局县级名录查无此机构，共 %d 条" % (media, len(notfound)), ""]
            for name, url, comment in sorted(notfound):
                lines += m3u_entry(name, emit(url), "电视·名录查无" if media == "tv" else "广播·名录查无", comment)
            (args.out / ("not-found-%s.m3u" % media)).write_text("\n".join(lines) + "\n", encoding="utf-8")

        summary.append((media, len(supplement), len(review), run_id, len(single), len(notfound)))

    # 合并成两个总表（电视在前、广播在后），文件名不带媒体类型
    for stem, title in (("1-verified-county", "锚点缺口·广电总局县级名录已核实"),
                        ("2-manual-review", "待人工确认"),
                        ("3-prefecture-only", "地名属���市但锚点未登记该频道"),
                        ("4-not-found", "总局县级名录查无")):
        merged = ["#EXTM3U", "# %s —— 合并电视与广播" % title, ""]
        for media in ("tv", "radio"):
            prefix = {"1-verified-county": "supplement", "2-manual-review": "manual-review",
                      "3-prefecture-only": "prefecture-only", "4-not-found": "not-found"}[stem]
            part = args.out / ("%s-%s.m3u" % (prefix, media))
            if not part.is_file():
                continue
            for line in part.read_text(encoding="utf-8").splitlines():
                if line.startswith("# tv") or line.startswith("# radio"):
                    merged.append("#")
                    merged.append(line)
                elif line.startswith("#EXTM3U") or line == "":
                    continue
                else:
                    merged.append(line)
        (args.out / (stem + ".m3u")).write_text("\n".join(merged) + "\n", encoding="utf-8")

    for media, ns, nr, run_id, n1, n2 in summary:
        print("%s（run %s）：总局核实县级台 %d，待人工确认 %d，地市未登记 %d，名录查无 %d" % (media, run_id, ns, nr, n1, n2))
    print("已写入 %s" % args.out)
    return 0


if __name__ == "__main__":
    sys.exit(main())
