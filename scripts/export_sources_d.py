#!/usr/bin/env python3
"""导出 config/sources.d/*.yaml —— 服务端读取的源清单。

默认从 data/state.db 的 source 表导出（阶段一登记的全部源）；`--from-catalog` 改为拆分 catalog/sources.yaml。
字段原样保留，按 type 分文件并加上 schema / updated 头。可重复运行。
用法：python scripts/export_sources_d.py [--from-catalog]
"""
from __future__ import annotations

import argparse
import datetime as dt
import sqlite3
from pathlib import Path

import yaml

ROOT = Path(__file__).resolve().parent.parent
DB = ROOT / "data" / "state.db"
CATALOG = ROOT / "catalog" / "sources.yaml"
OUT = ROOT / "config" / "sources.d"
ORDER = ["iptv", "radio", "live", "vod", "music"]
PREFIX = {"iptv": "10", "radio": "20", "live": "30", "vod": "40", "music": "50"}
FIELDS = ["source_id", "name", "url", "type", "kind", "origin", "priority", "license", "tier", "robots",
          "request_profile", "enabled", "rate_limit", "headers", "expect_format", "scope_hint", "note", "added_at"]


class _Dumper(yaml.SafeDumper):
    pass


def _str(dumper: yaml.Dumper, data: str):
    style = "|" if "\n" in data else None
    return dumper.represent_scalar("tag:yaml.org,2002:str", data, style=style)


_Dumper.add_representer(str, _str)


def from_db() -> list[dict]:
    conn = sqlite3.connect(f"file:{DB.as_posix()}?mode=ro", uri=True)
    conn.row_factory = sqlite3.Row
    rows = conn.execute("SELECT * FROM source ORDER BY source_id").fetchall()
    out = []
    for r in rows:
        item = {k: r[k] for k in FIELDS if k in r.keys() and r[k] not in (None, "")}
        if isinstance(item.get("request_profile"), str):
            import json
            item["request_profile"] = json.loads(item["request_profile"])
        item["enabled"] = bool(r["enabled"])
        out.append(item)
    return out


def from_catalog() -> list[dict]:
    doc = yaml.safe_load(CATALOG.read_text(encoding="utf-8"))
    return doc["sources"]


def main() -> int:
    ap = argparse.ArgumentParser()
    ap.add_argument("--from-catalog", action="store_true")
    args = ap.parse_args()
    sources = from_catalog() if args.from_catalog else from_db()
    groups: dict[str, list] = {t: [] for t in ORDER}
    for s in sources:
        groups.setdefault(s["type"], []).append(s)
    OUT.mkdir(parents=True, exist_ok=True)
    for old in OUT.glob("*.yaml"):
        old.unlink()
    written = []
    for t in ORDER:
        items = groups.get(t, [])
        if not items:
            continue
        out = {}
        out["schema"] = "cnstream/sources/v1"
        out["updated"] = dt.date.today().isoformat()
        out["sources"] = items
        path = OUT / f"{PREFIX[t]}-{t}.yaml"
        path.write_text(
            yaml.dump(out, Dumper=_Dumper, allow_unicode=True, sort_keys=False, width=1000),
            encoding="utf-8",
        )
        written.append((path.name, len(items)))
    for name, n in written:
        print(f"{name}: {n} sources")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
