#!/usr/bin/env python3
"""把 CNRTINFOS 的 Release 包导入本项目（离线，全程不联网）。

本项目只消费 cnrtinfos 的「频道锚点」：台号 / id / 名称 / 别名 / 频率。
数据来自 GitHub Release 附件 cnrtinfos-<版本>.zip（或已解压的 dist/ 目录），
导入后写两个文件：

    config/anchor/cnrtinfos.json   频道锚点；服务端 AnchorIndex 与 scripts/_cnmatch.py 共用
    config/anchor/source.json      来源台账：版本、包与锚点的 sha256、频道数、导入时间

用法：
    # 标准姿势：把 Release 包放到 vendor/ 再导入（旁边有 SHA256SUMS.txt 会自动校验）
    python scripts/import_cnrtinfos.py --zip vendor/cnrtinfos-20261206.zip

    # 显式指定校验和文件
    python scripts/import_cnrtinfos.py --zip vendor/cnrtinfos-20261206.zip \
        --sums vendor/SHA256SUMS.txt

    # 开发时直接用 cnrtinfos 仓库的 dist/（等价于同一个文件，跳过打解压）
    python scripts/import_cnrtinfos.py --from-dist ../CNRTINFOS/dist
    # 上游 generatedAt 不随 Release 变化时，用 --version 记 Release 标签
    python scripts/import_cnrtinfos.py --from-dist ../CNRTINFOS/dist --version 20261223

    # 只校验现有锚点与 source.json 是否一致（CI / 提交前）
    python scripts/import_cnrtinfos.py --check

    # 看会发生什么，但不落盘
    python scripts/import_cnrtinfos.py --zip vendor/cnrtinfos-20261206.zip --dry-run

导入后调用 POST /api/v1/admin/reload 即热加载锚点，不需要重启容器。
"""
import argparse
import hashlib
import json
import os
import re
import sys
import tempfile
import zipfile
from datetime import datetime, timedelta, timezone
from pathlib import Path

try:
    sys.stdout.reconfigure(encoding="utf-8", errors="replace")
    sys.stderr.reconfigure(encoding="utf-8", errors="replace")
except (AttributeError, ValueError):
    pass

ROOT = Path(__file__).resolve().parent.parent
ANCHOR = ROOT / "config" / "anchor" / "cnrtinfos.json"
SOURCE = ROOT / "config" / "anchor" / "source.json"
# 台标落到 data/logos/x256/，由服务端 /logos/x256/<台号>.png 直接托管（不走 CDN）
LOGOS = ROOT / "data" / "logos" / "x256"
LOGO_PREFIX = "images/channels/x256/"
CNRT_MEMBER = "dist/cnrtinfos.json"
TZ = timezone(timedelta(hours=8))
SCHEMA = "cnrtinfos/v1"
SOURCE_SCHEMA = "cnstream/anchor-source/v1"
MIN_CHANNELS = 500          # 低于这个数几乎一定是拿错了文件
MIN_KEEP_RATIO = 0.90       # 新锚点频道数掉太多时默认拒绝，需 --force
REQUIRED = ("id", "number", "name", "mediaType")


def sha256_bytes(data: bytes) -> str:
    return hashlib.sha256(data).hexdigest()


def read_zip(archive: Path, sums: Path | None):
    """读包里的 dist/cnrtinfos.json；返回 (内容, 包名, 包 sha256, 成员读取器, 成员清单)。"""
    with zipfile.ZipFile(archive) as zf:
        names = zf.namelist()
        if CNRT_MEMBER not in names:
            raise SystemExit("%s 里没有 %s；这不是 cnrtinfos 的 Release 包" % (archive, CNRT_MEMBER))
        raw = zf.read(CNRT_MEMBER)
        logos = {n: zf.read(n) for n in names if n.startswith(LOGO_PREFIX) and n.endswith(".png")}
    package_hash = sha256_bytes(archive.read_bytes())
    if sums is not None:
        want = read_sums(sums).get(archive.name)
        if want is None:
            raise SystemExit("%s 里没有 %s 的校验和" % (sums, archive.name))
        if want != package_hash:
            raise SystemExit("压缩包 sha256 不符\n  期望 %s\n  实际 %s" % (want, package_hash))
    return raw, archive.name, package_hash, logos


def read_sums(path: Path) -> dict[str, str]:
    out = {}
    for line in path.read_text(encoding="utf-8").splitlines():
        parts = line.split()
        if len(parts) == 2 and re.fullmatch(r"[0-9a-f]{64}", parts[0]):
            out[parts[1].lstrip("*")] = parts[0]
    return out


def read_dist(dist: Path):
    """从 cnrtinfos 仓库的 dist/ 直接读；台标在仓库根的 images/channels/x256/。"""
    path = dist / "cnrtinfos.json"
    if not path.is_file():
        raise SystemExit("%s 不存在" % path)
    raw = path.read_bytes()
    logos = {}
    logo_dir = dist.parent / LOGO_PREFIX
    if logo_dir.is_dir():
        for png in sorted(logo_dir.glob("*.png")):
            logos[LOGO_PREFIX + png.name] = png.read_bytes()
    return raw, path.name, sha256_bytes(raw), logos


def validate(doc: dict) -> list[str]:
    problems: list[str] = []
    if doc.get("schema") != SCHEMA:
        problems.append("schema 不是 %s：%r" % (SCHEMA, doc.get("schema")))
    generated = doc.get("generatedAt")
    if not isinstance(generated, str) or not re.fullmatch(r"\d{4}-\d{2}-\d{2}", generated):
        problems.append("generatedAt 缺失或格式不对：%r" % (generated,))
    channels = doc.get("channels")
    if not isinstance(channels, list):
        problems.append("channels 不是数组")
        return problems
    if len(channels) < MIN_CHANNELS:
        problems.append("channels 只有 %d 条，低于下限 %d" % (len(channels), MIN_CHANNELS))

    ids, numbers = set(), set()
    for ch in channels:
        if not isinstance(ch, dict):
            problems.append("channels 里出现非对象")
            break
        for key in REQUIRED:
            if not isinstance(ch.get(key), str) or not ch.get(key):
                problems.append("频道 %r 缺字段 %s" % (ch.get("id") or ch.get("name"), key))
        ident, number = ch.get("id"), ch.get("number")
        if ident in ids:
            problems.append("id 重复：%s" % ident)
        if number in numbers:
            problems.append("台号重复：%s" % number)
        ids.add(ident)
        numbers.add(number)
        if not re.fullmatch(r"\d{10}", str(number)):
            problems.append("台号不是 10 位：%r（%s）" % (number, ident))
        if ch.get("mediaType") not in ("tv", "radio"):
            problems.append("mediaType 非法：%r（%s）" % (ch.get("mediaType"), ident))

    stats = doc.get("stats")
    if isinstance(stats, dict) and isinstance(stats.get("channels"), int) and stats["channels"] != len(channels):
        problems.append("stats.channels=%d 与实际 %d 条不一致" % (stats["channels"], len(channels)))
    return problems


def summarize(doc: dict) -> dict:
    channels = doc["channels"]
    return {
        "total": len(channels),
        "tv": sum(1 for c in channels if c.get("mediaType") == "tv"),
        "radio": sum(1 for c in channels if c.get("mediaType") == "radio"),
        "frequencies": sum(len(c.get("frequencies") or []) for c in channels),
        "aliases": sum(len(c.get("aliases") or []) for c in channels),
    }


def load_anchor(path: Path) -> dict | None:
    if not path.is_file():
        return None
    try:
        return json.loads(path.read_text(encoding="utf-8"))
    except (OSError, ValueError):
        return None


def diff_channels(old: dict | None, new: dict) -> str:
    if not old or "channels" not in old:
        return "首次导入"
    before = {c.get("id") for c in old["channels"]}
    after = {c.get("id") for c in new["channels"]}
    added, removed = after - before, before - after
    if not added and not removed:
        return "频道集合无变化"
    parts = []
    if added:
        parts.append("新增 %d（%s）" % (len(added), "、".join(sorted(added)[:5])))
    if removed:
        parts.append("移除 %d（%s）" % (len(removed), "、".join(sorted(removed)[:5])))
    return "；".join(parts)


def atomic_write(path: Path, data: bytes) -> None:
    path.parent.mkdir(parents=True, exist_ok=True)
    fd, tmp = tempfile.mkstemp(dir=str(path.parent), prefix=".%s." % path.name, suffix=".tmp")
    try:
        with os.fdopen(fd, "wb") as fh:
            fh.write(data)
            fh.flush()
            os.fsync(fh.fileno())
        os.replace(tmp, path)
    except BaseException:
        try:
            os.unlink(tmp)
        except OSError:
            pass
        raise


def export_logos(logos: dict[str, bytes], dry_run: bool) -> int:
    """把包里的 x256 台标 PNG 落到 data/logos/x256/；返回图片数。

    只取 PNG：M3U 的 tvg-logo 走位图最稳，WebP 兼容性差；一份约 27 MB。
    包更新后，旧版本遗留的、本包里已不存在的 PNG 会被清掉。
    """
    wanted = {member[len(LOGO_PREFIX):]: data for member, data in logos.items()}
    if not wanted:
        return 0
    if dry_run:
        return len(wanted)
    LOGOS.mkdir(parents=True, exist_ok=True)
    for stem, data in wanted.items():
        target = LOGOS / stem
        if target.is_file() and target.stat().st_size == len(data):
            continue
        atomic_write(target, data)
    for stale in LOGOS.glob("*.png"):
        if stale.name not in wanted:
            stale.unlink()
    return len(wanted)


def check() -> int:
    if not ANCHOR.is_file():
        print("FAIL config/anchor/cnrtinfos.json 不存在", file=sys.stderr)
        return 1
    if not SOURCE.is_file():
        print("FAIL config/anchor/source.json 不存在（先跑一次导入）", file=sys.stderr)
        return 1
    # 与导入时同一套规范化：CRLF 与 LF 视为同一份内容
    anchor_raw = ANCHOR.read_bytes().replace(b"\r\n", b"\n")
    anchor = load_anchor(ANCHOR)
    meta = json.loads(SOURCE.read_text(encoding="utf-8"))
    problems = validate(anchor) if isinstance(anchor, dict) else ["锚点不是合法 JSON 对象"]
    if meta.get("anchorSha256") != sha256_bytes(anchor_raw):
        problems.append("锚点 sha256 与 source.json 记录不一致（锚点被手改过？）")
    if isinstance(anchor, dict) and isinstance(meta.get("channels"), dict):
        actual = summarize(anchor)
        if meta["channels"].get("total") != actual["total"]:
            problems.append("source.json 记录 %s 条，实际 %d 条" % (meta["channels"].get("total"), actual["total"]))
    if problems:
        for p in problems:
            print("FAIL " + p, file=sys.stderr)
        return 1
    print("OK 锚点 %s：%d 条（电视 %d / 广播 %d），版本 %s，sha256 %s" % (
        "config/anchor/cnrtinfos.json", meta["channels"]["total"], meta["channels"]["tv"],
        meta["channels"]["radio"], meta.get("version"), meta["anchorSha256"][:12]))
    return 0


def main() -> int:
    ap = argparse.ArgumentParser(description="从 cnrtinfos Release 包导入频道锚点（离线）")
    src = ap.add_mutually_exclusive_group(required=False)
    src.add_argument("--zip", type=Path, help="cnrtinfos-<版本>.zip（Release 附件）")
    src.add_argument("--from-dist", type=Path, help="cnrtinfos 仓库的 dist/ 目录（开发用）")
    ap.add_argument("--sums", type=Path, help="SHA256SUMS.txt；默认取压缩包同目录下的同名文件")
    ap.add_argument("--check", action="store_true", help="只校验现有锚点，不改文件")
    ap.add_argument("--dry-run", action="store_true", help="只报告，不落盘")
    ap.add_argument("--force", action="store_true", help="允许频道数下降超过 10%%（默认拒绝）")
    ap.add_argument("--version", help="记入 source.json 的版本号；默认取锚点里的 generatedAt。"
                    "上游不随 Release 改 generatedAt 时填 Release 标签（如 20261223）")
    args = ap.parse_args()

    if args.check:
        return check()
    if not args.zip and not args.from_dist:
        ap.error("需要 --zip、--from-dist 或 --check 之一")

    if args.zip:
        archive = args.zip.resolve()
        if not archive.is_file():
            raise SystemExit("找不到压缩包 %s" % archive)
        sums = args.sums or (archive.parent / "SHA256SUMS.txt")
        sums = sums if sums.is_file() else None
        raw, package, package_hash, logos = read_zip(archive, sums)
        origin = "release-zip"
    else:
        dist = args.from_dist.resolve()
        raw, package, package_hash, logos = read_dist(dist)
        origin = "dist"

    try:
        doc = json.loads(raw.decode("utf-8"))
    except (UnicodeDecodeError, ValueError) as exc:
        raise SystemExit("锚点不是合法 JSON：%s" % exc)

    problems = validate(doc)
    if problems:
        for p in problems:
            print("FAIL " + p, file=sys.stderr)
        raise SystemExit("锚点校验未通过，未写入任何文件")

    old = load_anchor(ANCHOR)
    stats = summarize(doc)
    if old and isinstance(old.get("channels"), list):
        kept = stats["total"] / max(1, len(old["channels"]))
        if kept < MIN_KEEP_RATIO and not args.force:
            raise SystemExit("新锚点频道数只有原有的 %.1f%%（%d -> %d），确认无误请加 --force" % (
                kept * 100, len(old["channels"]), stats["total"]))

    # .gitattributes 声明 * text=auto eol=lf：Git 会把锚点规范成 LF 再入库。
    # 这里先规范化，保证 source.json 记的 sha256 就是仓库里的那份，
    # 换机克隆后 python scripts/import_cnrtinfos.py --check 才不会误报「被手改过」。
    raw = raw.replace(b"\r\n", b"\n")
    anchor_hash = sha256_bytes(raw)
    version = args.version or str(doc.get("generatedAt", "")).replace("-", "") or "unknown"
    meta = {
        "schema": SOURCE_SCHEMA,
        "importer": "scripts/import_cnrtinfos.py",
        "origin": origin,
        "package": package,
        "packageSha256": package_hash,
        "anchor": "cnrtinfos.json",
        "anchorSha256": anchor_hash,
        "anchorBytes": len(raw),
        "upstreamSchema": doc.get("schema"),
        "version": version,
        "generatedAt": doc.get("generatedAt"),
        "channels": {k: stats[k] for k in ("total", "tv", "radio")},
        "frequencies": stats["frequencies"],
        "aliases": stats["aliases"],
        "importedAt": datetime.now(TZ).replace(microsecond=0).isoformat(),
    }

    print("包      %s" % package)
    print("版本    %s（%s）" % (version, doc.get("generatedAt")))
    print("频道    %d（电视 %d / 广播 %d / 频率 %d / 别名 %d）" % (
        stats["total"], stats["tv"], stats["radio"], stats["frequencies"], stats["aliases"]))
    print("变化    %s" % diff_channels(old, doc))
    print("sha256  %s" % anchor_hash)
    print("台标    %d 张 x256 PNG" % len(logos))
    if args.dry_run:
        print("dry-run：未写入任何文件")
        return 0

    atomic_write(ANCHOR, raw)
    written = export_logos(logos, dry_run=False)
    meta["logos"] = {"dir": "data/logos/x256", "files": written}
    atomic_write(SOURCE, (json.dumps(meta, ensure_ascii=False, indent=2) + "\n").encode("utf-8"))
    print("写入    config/anchor/cnrtinfos.json")
    print("写入    config/anchor/source.json")
    print("写入    data/logos/x256/（%d 张）" % written)
    print("下一步  curl -X POST -H \"X-CNStream-Admin: $(cat data/admin.token)\" http://127.0.0.1:8931/api/v1/admin/reload")
    return 0


if __name__ == "__main__":
    sys.exit(main())
