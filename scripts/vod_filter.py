#!/usr/bin/env python3
"""VOD 筛选：只保留「影视成品」（电影/剧集/动漫/综艺/纪录片），剔除碎片与 UGC。

判定顺序：
  1) 标题黑名单（预告/花絮/片段/解说/混剪/直播回放/资讯…）→ 直接丢
  2) 结构：有专辑/剧集结构（albumId / season_id / seriesId）→ 视为成品
  3) 无结构时看分类白名单 + 时长门槛（电影 ≥60min，剧集/动漫/综艺单集 ≥15min，纪录 ≥20min）
  4) UGC 平台（B站）没有 season_id → 丢

输出：{keep, category, reasons[], tags[]}
"""
import re
import sys

sys.stdout.reconfigure(encoding="utf-8", errors="replace")

# 平台分类 → 我们的 category 标签（影视成品白名单）
CATEGORY_ALLOW = {
    "film": "category/film", "movie": "category/film", "电影": "category/film",
    "series": "category/series", "tv": "category/series", "电视剧": "category/series", "剧集": "category/series",
    "anime": "category/anime", "番剧": "category/anime", "动漫": "category/anime",
    "variety": "category/variety", "综艺": "category/variety",
    "doc": "category/doc", "documentary": "category/doc", "纪录": "category/doc", "纪录片": "category/doc",
    "kids": "category/kids", "少儿": "category/kids",
    "short-drama": "category/short-drama", "shortdrama": "category/short-drama",
    "duanju": "category/short-drama", "短剧": "category/short-drama", "微短剧": "category/short-drama",
}
# 明确不是影视成品的分类
CATEGORY_DENY = {"news", "新闻", "sports", "体育", "game", "游戏", "music", "音乐", "edu", "教育",
                 "shopping", "购物", "life", "生活", "vlog", "短视频", "搞笑", "美食", "travel", "旅游"}

REJECT_TITLE = re.compile(
    r"预告|片花|花絮|片段|抢先|速看|解说|混剪|剪辑|二创|reaction|直播回放|回放|幕后|探班|"
    r"资讯|新闻|广告|未播|NG|彩蛋|特辑|拍摄花絮|精彩看点|高能|名场面|cut\b|合集\d*|盘点",
    re.I)

# 时长门槛（秒）
MIN_SECONDS = {"category/film": 60 * 60, "category/series": 15 * 60, "category/anime": 15 * 60,
               "category/variety": 15 * 60, "category/doc": 20 * 60, "category/kids": 5 * 60,
               "category/short-drama": 45}
# 短剧的上限：单集不该超过 5 分钟（超了就是普通剧）
MAX_SECONDS = {"category/short-drama": 5 * 60}
# 短剧要求的最少集数
MIN_EPISODES = {"category/short-drama": 10}


def _has_album(rec):
    for k in ("albumId", "album_id", "season_id", "seasonId", "seriesId", "series_id", "tvId"):
        v = rec.get(k)
        if v and str(v) not in ("0", "", "None"):
            return True
    return bool(rec.get("episode_count") or rec.get("episodes") or rec.get("totalEpisode"))


def _duration_sec(rec):
    for k, mult in (("duration", 1), ("durationSec", 1), ("length", 1), ("durationMs", 0.001),
                    ("timeLength", 1)):
        v = rec.get(k)
        try:
            if v not in (None, "", "None"):
                return int(float(v) * mult)
        except (TypeError, ValueError):
            continue
    return None


def decide(rec, platform=""):
    """rec: dict（平台原始记录）；platform: bilibili/iqiyi/tencent/mgtv/youku/ixigua"""
    reasons = []
    title = str(rec.get("title") or rec.get("name") or "")
    cat_raw = str(rec.get("category") or rec.get("channel_id") or rec.get("channel") or "").strip().lower()
    cat = CATEGORY_ALLOW.get(cat_raw) or CATEGORY_ALLOW.get(str(cat_raw))
    if not cat:
        # 平台用数字 channel_id 时，由调用方先映射成语义名再传进来
        cat = rec.get("category_tag")

    if REJECT_TITLE.search(title):
        return {"keep": False, "category": cat, "reasons": ["标题像碎片/预告/UGC"], "tags": []}
    if cat_raw in CATEGORY_DENY:
        return {"keep": False, "category": None, "reasons": ["分类不属于影视成品"], "tags": []}
    if not cat:
        return {"keep": False, "category": None, "reasons": ["分类未识别，无法确认是影视成品"], "tags": []}

    album = _has_album(rec)
    dur = _duration_sec(rec)
    limit = MIN_SECONDS.get(cat, 15 * 60)

    # 短剧单独一条规则：有剧集结构、集数够、单集短
    if cat == "category/short-drama":
        eps = rec.get("episode_count") or rec.get("totalEpisode") or rec.get("episodes")
        try:
            eps = int(float(eps)) if eps not in (None, "", "None") else None
        except (TypeError, ValueError):
            eps = None
        if eps is not None and eps < MIN_EPISODES[cat]:
            return {"keep": False, "category": cat, "reasons": ["集数 %s < %s" % (eps, MIN_EPISODES[cat])], "tags": []}
        if dur is not None:
            if dur < limit:
                return {"keep": False, "category": cat, "reasons": ["单集 %ds < %ds" % (dur, limit)], "tags": []}
            if dur > MAX_SECONDS[cat]:
                return {"keep": False, "category": cat, "reasons": ["单集 %ds > %ds，不是短剧" % (dur, MAX_SECONDS[cat])], "tags": []}
        if not album and eps is None:
            return {"keep": False, "category": cat, "reasons": ["无剧集结构，无法确认是短剧"], "tags": []}
        tags = [cat]
        if rec.get("payMark") in ("1", 1, True) or rec.get("isVip") or rec.get("vip"):
            tags.append("feature/paid")
        return {"keep": True, "category": cat, "reasons": ["短剧：有剧集结构"], "tags": tags}

    if platform == "bilibili" and not rec.get("season_id"):
        return {"keep": False, "category": cat, "reasons": ["B站 UGC（无 season_id），非成品"], "tags": []}
    if album:
        tags = [cat]
        if rec.get("payMark") in ("1", 1, True) or rec.get("isVip") or rec.get("vip"):
            tags.append("feature/paid")
        return {"keep": True, "category": cat, "reasons": ["有专辑/剧集结构"], "tags": tags}
    if dur is None:
        return {"keep": False, "category": cat, "reasons": ["无专辑结构且无时长，无法判定"], "tags": []}
    if dur < limit:
        return {"keep": False, "category": cat, "reasons": ["时长 %ds < %ds" % (dur, limit)], "tags": []}
    return {"keep": True, "category": cat, "reasons": ["时长达标（%ds）" % dur], "tags": [cat]}


if __name__ == "__main__":
    cases = [
        ({"title": "欢迎来龙餐馆", "albumId": "5322069590536500", "channel_id": "1", "category_tag": "category/film", "payMark": "1"}, "iqiyi"),
        ({"title": "《狂飙》第01集", "season_id": "123", "category_tag": "category/series"}, "bilibili"),
        ({"title": "【预告】某某电影终极预告", "albumId": "1", "category_tag": "category/film"}, "iqiyi"),
        ({"title": "这尺度国内绝对过不了审", "duration": 300, "category_tag": "category/film"}, "bilibili"),
        ({"title": "新闻联播 20261204", "duration": 1800, "category_tag": "category/series"}, "iqiyi"),
        ({"title": "好一个乖乖女", "episode_count": 88, "duration": 120, "category_tag": "category/short-drama"}, "hongguo"),
        ({"title": "某某短剧", "episode_count": 3, "duration": 90, "category_tag": "category/short-drama"}, "hongguo"),
        ({"title": "某剧第1集", "episode_count": 40, "duration": 2700, "category_tag": "category/short-drama"}, "hongguo"),
    ]
    for rec, plat in cases:
        print(plat, "|", rec["title"][:20], "→", decide(rec, plat))
