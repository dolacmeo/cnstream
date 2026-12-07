#!/usr/bin/env python3
"""名称匹配：把运营商 EPG 里的叫法匹配到本仓库的频道。

用法：
    python scripts/match.py "CCTV1高清"
    python scripts/match.py --media tv "洛阳综合"
    python scripts/match.py --demo
    python scripts/match.py --batch epg.tsv
    python scripts/match.py --batch epg.tsv --unmatched out.txt
    python scripts/match.py --batch - --media radio < epg.tsv

规则链：
    NFKC 折叠 → 繁转简（OpenCC，可选依赖） → 去括号内容 → 去空格/连字符/间隔号
    → 去「高清/4K/频道/综合/电信」等音质与来源噪声、CCTV-0x 编号归一
    → 名称与别名精确匹配 → 2-gram 相似度（默认阈值 0.72） → 包含式兜底（省字 / 加前缀）
索引按 mediaType 分桶：同一归一化名可同时指向电视与广播（如「石家庄」），
用 --media 或批量第 3 列消歧，不再让先入库的一方遮蔽另一方。

包含式兜底对付运营商 EPG 的两种写法，两个方向权重不同：
    - 多写前缀（库「东方卫视」，EPG「上海东方卫视」）→ cand in key，权重高
    - 省字（库「石家庄新闻综合频道」，EPG「石家庄综合频道」）→ key in cand，权重低
同分时先比原始名称 2-gram 重合度，再比名称长度（短者优先）。
电视/广播同名时用 --media 或批量文件第 3 列消除歧义。

批量文件格式（TSV，首行可为注释）：query [tab] 期望台号 [tab] tv|radio
输出列：query / name / id / number / score / method / ok
"""
import argparse
import json
import os
import re
import sys
import unicodedata
from pathlib import Path

try:  # Windows 控制台可能用 GBK，别名里存在 ᴴᴰ 等字符，避免直接崩掉
    sys.stdout.reconfigure(errors="replace")
    sys.stderr.reconfigure(errors="replace")
except (AttributeError, ValueError):
    pass

ROOT = Path(__file__).resolve().parent.parent

# 锚点位置：优先环境变量，其次与服务端同一份 config/anchor/cnrtinfos.json。
# 旧版本指向 ROOT/dist/cnrtinfos.json —— 那是 cnrtinfos 仓库自己的产物路径，本仓库没有，
# 导致 load_index() 永远返回空、匹配全部落空。锚点由 scripts/import_cnrtinfos.py 导入。
DIST = Path(os.environ.get("CNSTREAM_ANCHOR") or (ROOT / "config" / "anchor" / "cnrtinfos.json"))

# 质量/来源噪声：这些词不参与频道身份判断。
# 4K/8K 不在这里全局删除：CCTV-4K / CCTV-8K 是独立频道，需保留品牌号。
DROP = (
    "超高清", "uhd", "高清", "hd", "频道", "综合", "电视台",
    "高码", "标清", "普清", "超清", "ipv6", "itv", "pdtv",
    "咪咕", "北联", "东联", "斯特", "电信", "联通", "移动",
)
DOTS = "·•﹒．・"
BRACKETED = re.compile(r"\(.*?\)|（.*?）|\[.*?\]|【.*?】|「.*?」")
SOURCE_PREFIX = re.compile(r"^备用源\d*\s*[:：]")
CCTV_NUMBER_ZERO = re.compile(r"(?i)(CCTV|CETV)[-\s_]*0+(\d+)")
CCTV5_PLUS = re.compile(r"(?i)\bCCTV[-\s_]*0?5\s*[Pp]\b")
MEGABIT_SUFFIX = re.compile(r"\d+[mM]\d+")
RESOLUTION_SUFFIX = re.compile(r"\d{3,4}[pPiI]")

try:  # 可选依赖：繁转简；缺失时退化为原文
    from opencc import OpenCC

    _T2S = OpenCC("t2s")
except Exception:  # pragma: no cover - 环境未安装时
    _T2S = None


def _fold(text: str) -> str:
    """NFKC + 繁转简 + 去括号/符号，保留频道名主体。"""
    text = unicodedata.normalize("NFKC", text)
    if _T2S is not None:
        text = _T2S.convert(text)
    text = BRACKETED.sub("", text)
    # 先在带空格的原串上删「8m1080 / 1080P」，避免先去空格后把频道号一起吃掉。
    text = MEGABIT_SUFFIX.sub("", text)
    text = RESOLUTION_SUFFIX.sub("", text)
    for dot in DOTS:
        text = text.replace(dot, "")
    return re.sub(r"[\s\-–—_]+", "", text).lower()


def normalize(text: str) -> str:
    """归一化频道名：用于名称/别名索引与查询匹配。"""
    text = _fold(text)
    text = SOURCE_PREFIX.sub("", text)
    # 「中央电视台（综合）频道」是 CCTV-1 的旧称/全称，先于通用词删除处理。
    text = re.sub(r"中央(?:电视台)?(?:综合)?频道", "cctv1", text)
    text = re.sub(r"中国教育电视台?0?(\d)", r"cetv\1", text)
    text = text.replace("plus", "+").replace("＋", "+")
    text = CCTV_NUMBER_ZERO.sub(r"\1\2", text)
    text = CCTV5_PLUS.sub("cctv5+", text)
    # 4K/8K 作为频道品牌的一部分（CCTV-4K / CCTV-8K）时保留，其余按画质词删除。
    text = re.sub(r"(?<!cctv)4k", "", text)
    text = re.sub(r"(?<!cctv)8k", "", text)
    for token in DROP:
        text = text.replace(token, "")
    return text


def normalize_exact(text: str) -> str:
    """只折叠符号与繁简，不删修饰词；用于同分决胜。"""
    return _fold(text)


def bigrams(text: str) -> set:
    return {text[i:i + 2] for i in range(len(text) - 1)} if len(text) > 1 else {text}


def similarity(a: str, b: str) -> float:
    A, B = bigrams(a), bigrams(b)
    return len(A & B) / max(1, len(A | B))


def load_index() -> dict:
    """归一化名称 -> 频道记录列表。

    同一 key 可对应电视/广播两条记录（例如「石家庄综合频道」与
    「石家庄综合」都归一化为「石家庄」），因此按 mediaType 分桶，
    用 --media 或批量第 3 列消歧。
    """
    if not DIST.exists():
        return {}
    data = json.loads(DIST.read_text(encoding="utf-8"))
    idx: dict[str, list[dict]] = {}
    for ch in data["channels"]:
        rec = {"number": ch["number"], "id": ch["id"], "name": ch["name"],
               "mediaType": ch.get("mediaType")}
        for text in [ch["name"], *ch.get("aliases", [])]:
            key = normalize(text)
            if not key:
                continue
            bucket = idx.setdefault(key, [])
            if all(item["number"] != ch["number"] for item in bucket):
                bucket.append(rec)
    return idx


def match(query: str, idx: dict, threshold: float = 0.72, limit: int = 3, media=None) -> list:
    key = normalize(query)
    if not key:
        return []
    if key in idx:
        exact = [rec for rec in idx[key] if not media or rec.get("mediaType") == media]
        if exact:
            exact.sort(key=lambda rec: (len(rec["name"]), rec["number"]))
            return [(1.0, rec, "exact") for rec in exact[:limit]]
    q_raw = bigrams(normalize_exact(query))
    best: dict[str, tuple] = {}
    for cand, recs in idx.items():
        for rec in recs:
            if media and rec.get("mediaType") != media:
                continue
            score = similarity(key, cand)
            if score >= threshold:
                item = (round(score, 3), rec, "fuzzy")
            elif len(key) >= 2 and (key in cand or cand in key):
                if cand in key:
                    cover = len(cand) / len(key)
                    intro = 0.74 + 0.25 * cover
                else:
                    cover = len(key) / len(cand)
                    intro = 0.72 + 0.20 * cover
                if cover < 0.5:
                    continue
                item = (round(intro, 3), rec, "contain")
            else:
                continue
            previous = best.get(rec["number"])
            if previous is None or item[0] > previous[0]:
                best[rec["number"]] = item
    scored = list(best.values())
    if not scored:
        return []

    def rank(item):
        score, rec, _ = item
        overlap = len(q_raw & bigrams(normalize_exact(rec["name"])))
        return (-score, -overlap, len(rec["name"]))

    return sorted(scored, key=rank)[:limit]


DEMO = [
    ("CCTV1高清", "0000000001", None),
    ("中央1套", "0000000001", None),
    ("央视3套", "0000000003", None),
    ("河北卫视频道", "1300000001", None),
    ("石家庄新闻综合频道", "1301000001", None),
    ("北京交通广播", "1100001005", None),
    # 运营商常见写法回归（A1）：省字 / 加前缀 / 电视广播同名
    ("石家庄综合频道", "1301000001", "tv"),
    ("上海东方卫视", "3100000002", "tv"),
    ("CCTV-01", "0000000001", "tv"),
    ("CCTV5P", "0000000018", "tv"),
    ("洛阳新闻", "4103000001", "tv"),
    ("洛阳综合", "4103000001", "tv"),
    ("不存在的频道", None, None),
]


def run_batch(path: str, idx: dict, threshold: float, unmatched_path, global_media=None) -> int:
    src = sys.stdin if path == "-" else open(path, encoding="utf-8")
    rows, matched, unmatched, expected_total = [], 0, [], 0
    try:
        for line in src:
            raw = line.rstrip("\r\n")
            if not raw.strip() or raw.startswith("#"):
                continue
            cols = raw.split("\t")
            query = cols[0].strip()
            expect = cols[1].strip() if len(cols) > 1 and cols[1].strip() else None
            hint = cols[2].strip() if len(cols) > 2 and cols[2].strip() else global_media
            if not query:
                continue
            if expect is not None:
                expected_total += 1
            res = match(query, idx, threshold, limit=1, media=hint or None) if idx else []
            if res:
                score, rec, method = res[0]
                ok = "" if expect is None else ("1" if rec["number"] == expect else "0")
                rows.append("\t".join([query, rec["name"], rec["id"], rec["number"],
                                       "%.3f" % score, method, ok]))
                matched += 1
            else:
                rows.append("\t".join([query, "-", "-", "-", "0.000", "miss", ""]))
                unmatched.append(query)
    finally:
        if path != "-":
            src.close()
    print("query\tname\tid\tnumber\tscore\tmethod\tok")
    for r in rows:
        print(r)
    correct = sum(1 for r in rows if r.split("\t")[-1] == "1")
    tail = ("，带期望值时准确 %d/%d（%.1f%%）" % (correct, expected_total, 100 * correct / expected_total)
            if expected_total else "")
    print("\n总计 %d 条：命中 %d，未匹配 %d%s" % (len(rows), matched, len(unmatched), tail),
          file=sys.stderr)
    if unmatched_path and unmatched:
        Path(unmatched_path).write_text("\n".join(unmatched) + "\n", encoding="utf-8")
        print("未匹配清单已写入 %s" % unmatched_path, file=sys.stderr)
    return 0


def main() -> int:
    ap = argparse.ArgumentParser()
    ap.add_argument("query", nargs="?")
    ap.add_argument("--demo", action="store_true")
    ap.add_argument("--batch")
    ap.add_argument("--unmatched")
    ap.add_argument("--threshold", type=float, default=0.72)
    ap.add_argument("--limit", type=int, default=3)
    ap.add_argument("--media", choices=["tv", "radio"], help="限定媒体类型，消除同名歧义")
    args = ap.parse_args()
    idx = load_index()
    if not idx:
        print("dist/cnrtinfos.json 不存在，--demo 使用内置样例", file=sys.stderr)
    if args.batch:
        return run_batch(args.batch, idx, args.threshold, args.unmatched, args.media)
    if args.demo or not args.query:
        failed = 0
        for query, expect, hint in DEMO:
            results = match(query, idx, args.threshold, args.limit, hint) if idx else []
            top = results[0] if results else (0.0, {"number": "-", "id": "-", "name": "-"}, "miss")
            ok = (expect is None and not results) or (expect is not None and top[1].get("number") == expect)
            failed += 0 if ok else 1
            print("%s %s -> %s [%s] score=%s %s" % (
                "OK  " if ok else "MISS", query, top[1].get("name"), top[1].get("number"),
                top[0], top[2]))
        print("demo: %d/%d passed" % (len(DEMO) - failed, len(DEMO)))
        return 0 if failed == 0 else 1
    results = match(args.query, idx, args.threshold, args.limit, args.media)
    print(json.dumps([{"score": s, "method": m, **r} for s, r, m in results],
                     ensure_ascii=False, indent=2))
    return 0 if results else 1


if __name__ == "__main__":
    sys.exit(main())
