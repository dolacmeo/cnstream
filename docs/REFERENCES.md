# 引用与致谢（REFERENCES）

> 本项目所有数据均来自公开渠道收集，所有算法、接口、字段结构均标注出处。
> 规则见 [rules.md](rules.md)：引用的开源项目必须在本文件登记来源与许可。

## 1. 数据源（清单 / 接口 / 目录）

| 来源 | 许可 | 我们用了什么 | 落在何处 |
|---|---|---|---|
| [iptv-org/iptv](https://github.com/iptv-org/iptv)（145.7k★） | Unlicense | 中国电视清单 `countries/cn.m3u` | `catalog/sources.yaml` → `community-iptv-org-cn` |
| [fanmingming/live](https://github.com/fanmingming/live)（29k★） | GPL-3.0 | 电视清单 `tv/m3u/itv.m3u` | `catalog/sources.yaml` → `community-fanmingming-itv` |
| [radio-browser](https://www.radio-browser.info/) API | public-domain | 中国电台目录 | `catalog/sources.yaml` → `community-radio-browser-cn` |
| [YanG-1989/m3u](https://github.com/YanG-1989/m3u)（11.5k★） | 未声明 | 咪咕轮播 42 路的频道清单（经 bowin6699/migu-live 转存） | `catalog/migu-channels.json` 的频道名与 Contentid |
| [cnrtinfos](https://github.com/dolacmeo/cnrtinfos)（本项目配套，版本 20261225） | MIT | 频道锚点：台号、id、名称、别名、广播频率、归一化规则 | Release 包 `vendor/cnrtinfos-<版本>.zip` 或 cnrtinfos 仓库的 `dist/` → `scripts/import_cnrtinfos.py` → `config/anchor/cnrtinfos.json`（版本与 sha256 记在 `config/anchor/source.json`）；服务端 `anchor.rs` 与 `scripts/_cnmatch.py` 共用同一份 |

## 2. 直播平台算法与接口

### 2.1 已接入（重写为 Python，未逐字拷贝）

| 项目 | ★ / 许可 | 用途 | 我们实现于 | 依据 |
|---|---|---|---|---|
| [wbt5/real-url](https://github.com/wbt5/real-url) | 7.8k / **GPL-2.0** | 虎牙 wsSecret、斗鱼 hlsH5Preview、快手、网易CC、YY、来疯、映客、秀色、六间房、花椒的取流思路 | `scripts/live_platforms.py` | 读源码理解算法后**用 Python 重写**；未搬运代码 |
| [ihmily/streamget](https://github.com/ihmily/streamget) | 291 / MIT | 抖音 `a_bogus`（`platforms/douyin/ab_sign.py`）、咪咕/YY/网易/映客平台实现 | `scripts/ab_sign.py`（**逐字拷贝**，MIT 允许） | 直接使用 |
| [develop202/migu_video](https://github.com/develop202/migu_video) | 1.4k / 未声明 | 咪咕 `playurl/v1` 的 salt/sign 与 `ddCalcu` 交织算法 | `scripts/live_platforms.py :: migu()` | 读源码后重写；常量运行时从上游解析，不落盘 |
| [bowin6699/migu-live](https://github.com/bowin6699/migu-live) | 3 / MIT | 咪咕轮播 42 路的「302 → 换 CDN 主机」技法 | `scripts/collect_migu_channels.py`、`scripts/gen_migu_m3u.py`、`scripts/collect.py :: parse_migu_m3u()` | 技法来自其 README/源码，重写 |
| [akiralereal/iptv](https://github.com/akiralereal/iptv) | 3.1k / **GPL-3.0** | 咪咕算法的模块化对照、失败码含义（`TIPS_NEED_LOGIN`/`COPYRIGHT_SHIELD_INVALID`） | 仅作核对，未搬运 | 交叉验证 |
| [power721/alist-tvbox](https://github.com/power721/alist-tvbox) | 3.2k / 未声明 | 网易 CC 的 `cc.163.com/api/category/live/` + `vapi` 接口 | `scripts/live_platforms.py :: cc()` | 读源码后重写 |
| [bililive-go/bililive-go](https://github.com/bililive-go/bililive-go) | 5.9k / GPL-3.0 | 网易 CC 旧 JSON 接口仍在用的证据 | 同上 | 仅参考 |
| [yescopys/box](https://github.com/yescopys/box) | 20 / 未声明 | YY `apiSearch/doSearch.json?t=120` 搜索入口 | `scripts/live_platforms.py :: yy()` | 读源码后重写 |
| [jym66/Dlink_Parse](https://github.com/jym66/Dlink_Parse) | 539 / MIT | 咪咕 `vms-worldcup` 备用接口 | 仅核对 | 未采用 |
| [yfang1644/kodi_plugins](https://github.com/yfang1644/kodi_plugins) | 5 / 未声明 | 咪咕 `playurl/v3` + rateType 参数 | 仅核对 | 未采用（v3 已返回黑名单） |
| [iyear/pure-live-core](https://github.com/iyear/pure-live-core) | 1.2k / AGPL-3.0 | 各平台房间号格式说明（`docs/API.md`） | 仅参考 | 未采用代码 |
| [wbt5/real-url](https://github.com/wbt5/real-url)（PP体育/爱奇艺体育部分） | 7.8k / **GPL-2.0** | 仅借鉴方法：苏宁 section 接口、oneplay 参数表、AES 解密思路；爱奇艺 base36→qpid 折叠 | `scripts/live_sports.py`（**全部自行实现**，无逐字拷贝） | 方法来自公开调用链，代码自写 |
| [LifeActor/ykdl](https://github.com/LifeActor/ykdl) | 1.5k / NOASSERTION | 花椒房间页 `sn`/`channel` 取流路线 | 仅核对（实测失效） | 未采用 |

### 2.2 逐字拷贝（vendor/，仅参考，**默认不接入**）

| 文件 | 上游 | 许可 | 说明 |
|---|---|---|---|
| `scripts/vendor/douyin_login.py` | [Youhai020616/douyin](https://github.com/Youhai020616/douyin) | MIT | Playwright 扫码登录，采集中不调用 |

> ✅ **许可状态**：
> 原先 `vendor/ppsport_stream.py`、`vendor/sports_iqiyi_stream.py` 是 real-url（GPL-2.0）的逐字拷贝，**已删除**。
> 现在 `scripts/vendor/` 只剩 MIT 许可的 `douyin_login.py`。
> PP体育与爱奇艺体育改为**借鉴公开调用链的方法、自行实现**，见 `scripts/live_sports.py`：
> - PP体育：sectionid → cid → oneplay 接口 → AES 解密 k → m3u8（全部自写）
> - 爱奇艺体育：base36 → qpid 折叠解码、ve=md5(...)，请求需站点 JS 的 vf（不伪造，记录缺口）
> 其余 GPL 项目（real-url、akiralereal/iptv、bililive-go、fanmingming/live）只借鉴接口形态与签名公式，代码一律自行实现。

### 2.4 主流视频平台元数据

| 项目 | ★ | 许可 | 我们用了什么 | 方式 |
|---|---|---|---|---|
| [SocialSisterYi/bilibili-API-collect](https://github.com/SocialSisterYi/bilibili-API-collect) | 20.1k | 未声明 | B 站影视/番剧/搜索/分区 API 的字段与参数说明 | 仅文档参考 |
| [soimort/you-get](https://github.com/soimort/you-get) | 56.8k | NOASSERTION | 各平台接口端点（如 mgtv 的 `video/info`、`episode/list`） | 只读端点事实，未拷贝代码 |
| [iawia002/lux](https://github.com/iawia002/lux) | 31.9k | MIT | 与 you-get 交叉验证平台覆盖 | 仅参考 |
| [zhangn1985/ykdl](https://github.com/zhangn1985/ykdl) | 1.5k | NOASSERTION | 国内站点覆盖清单 | 仅参考 |
| [yt-dlp/yt-dlp](https://github.com/yt-dlp/yt-dlp) | 212.7k | Unlicense | 腾讯/爱奇艺 extractor 的最新接口形态 | 仅参考 |
| [nilaoda/N_m3u8DL-RE](https://github.com/nilaoda/N_m3u8DL-RE) | 9.2k | MIT | 仅下载器，无元数据 | 排除 |
| [belerweb/youku-api](https://github.com/belerweb/youku-api) | 25 | 未声明 | 优酷 API 旧草案 | 存档 |
| [everyinfra/iqiyi-api](https://github.com/everyinfra/iqiyi-api) | 0 | MIT | 爱奇艺 search 示例（与我们实测的 pcw-api 一致） | 交叉验证 |

> 本批全部为「只读端点/文档」，无逐字拷贝；机器可读清单在 `catalog/vod-mainstream-apis.yaml`。
### 2.3 调研阶段看过、未采用代码的项目

| 项目 | 用途 |
|---|---|
| [ihmily/DouyinLiveRecorder](https://github.com/ihmily/DouyinLiveRecorder)（11.3k★, MIT） | 抖音取流与登录思路，未采用 |
| [liuchuancong/pure_live_TV](https://github.com/liuchuancong/pure_live_TV) | 直播平台清单调研 |
| [thep0y/lsar](https://github.com/thep0y/lsar) | 直播录制调研 |
| [orzogc/acfundanmu](https://github.com/orzogc/acfundanmu) | AcFun 弹幕/取流调研 |
| [hacksman/spider_world](https://github.com/hacksman/spider_world)、[TeamWiseFlow/xiaobei](https://github.com/TeamWiseFlow/xiaobei) | 抖音登录实现对比（未入库） |
| [zhmzjj310144/migu-sports](https://github.com/zhmzjj310144/migu-sports)（18★） | 纯 m3u 清单，无算法 |

## 3. 第三方工具

| 工具 | 用途 |
|---|---|
| [ffprobe](https://ffmpeg.org/) | 流探测（协议/编码），规划中 |
| [ego lite](https://github.com/CitroLabs/ego) | 浏览器抓包（虎牙搜索 DOM、咪咕首页播放器实测） |

## 4. 合规声明

1. 本项目只登记**公开可发现的地址与接口**，不破解 DRM、不伪造登录态、不绕过付费墙。
2. 所有地址带时效签名（B站 `expires`、虎牙 anti-code、斗鱼 `txSecret`、咪咕 `AuthInfo`），因此**不存频道快照**，只存接口与算法。
3. 版权归各权利人所有；本项目不存储、不分发音视频内容。

### 2.5 短剧平台）

| 项目 | ★ | 许可 | 用途 | 方式 |
|---|---|---|---|---|
| [scccslience-cell/awesome-chinese-short-drama](https://github.com/scccslience-cell/awesome-chinese-short-drama) | 2 | 未声明 | 短剧平台版图与 MAU 参考 | 仅参考 |
| [yangbin1322/hongguo-player](https://github.com/yangbin1322/hongguo-player) | 5817 | 未声明 | 红果短剧为 App 独占的证据（第三方客户端） | 仅阅读 README，未逆向 |
| [parallelpan/hongguo-downloader](https://github.com/parallelpan/hongguo-downloader) | 1128 | 未声明 | 同上（付费解析服务） | 仅阅读 README |
| [N3urda/hongguoTV](https://github.com/N3urda/hongguoTV) | 2190 | 未声明 | 同上（安卓 TV 客户端） | 仅参考 |
| [jackotom/hongguo-drama](https://github.com/jackotom/hongguo-drama) | 3034 | 未声明 | 同上（已暂停维护） | 仅参考 |
| [zhaodage/duanju](https://github.com/zhaodage/duanju) | 36 | 未声明 | 短剧搜索 API（网盘索引） | **不采用**：接口已死且属资源索引 |

> 本批全部为阅读/探测，无代码拷贝；短剧平台判定为 App 独占，按红线不逆向。

### 2.6 短剧开源项目实测 的 oss_survey）

| 项目 | ★ | 许可 | 用途 | 方式 |
|---|---|---|---|---|
| [kuoluoss/zhenguojian](https://github.com/kuoluoss/zhenguojian) | 505 | **GPL-3.0** | 7 个短剧站源的真实接口（红果/黄果/蓝果/黄豆） | 只读端点事实，**未拷贝代码**（GPL 不可搬运） |
| [Topkill/guoapp3](https://github.com/Topkill/guoapp3) | 42 | 未声明 | zhenguojian 的上游 | 仅阅读 |
| [DRDRDRRDDRDR/huangguo-web](https://github.com/DRDRDRRDDRDR/huangguo-web) | 305 | 未声明 | 黄果解析站 | 未采用 |
| [vps1986/hghub-clone](https://github.com/vps1986/hghub-clone) | 277 | 未声明 | HGhub 复刻 | 未采用 |
| [Erlmo/shortplay](https://github.com/Erlmo/shortplay) | 156 | 未声明 | DRM 解密播放器 | **排除（红线）** |
| [iosrxwy/fanqiehehe](https://github.com/iosrxwy/fanqiehehe) | 101 | MIT | 解锁会员 | **排除（红线）** |
| [abclq/home-dns-adblock](https://github.com/abclq/home-dns-adblock) | 189 | MIT | 红果/番茄 App 域名清单 | 仅参考 |

> 本批仍无逐字拷贝；`vendor/` 保持仅 `douyin_login.py`。

### 2.7 目标站的开源采集实现

| 项目 | ★ | 许可 | 用途 | 我们采用的部分 |
|---|---|---|---|---|
| [zhangbaio/hongguo](https://github.com/zhangbaio/hongguo) | 157 | 未声明 | 抖音短剧榜 / 快手短剧榜接口（原文实测公开可直调） | **接口事实**：`api.amemv.com`、`api.e.kuaishou.com` 两条 GET，已实现于 `scripts/vod_shortdrama.py` |
| [Gavinme/hmjc-flutter](https://github.com/Gavinme/hmjc-flutter) | 1 | 未声明 | 河马剧场门户接口客户端 | **接口形状**：`POST free-video-portal/portal/<code>`、`datas` 公参、路径码 1103/1121/1125/1132；卡在公参加密 |
| [kuoluoss/zhenguojian](https://github.com/kuoluoss/zhenguojian) | 505 | GPL-3.0 | 红果签名实现 | **仅读** `provider_hongguo_sign.go` 的签名形状，未拷贝代码 |
| [Evil0ctal/Douyin_TikTok_Download_API](https://github.com/Evil0ctal/Douyin_TikTok_Download_API) | 21720 | Apache-2.0 | 抖音数据采集 API（备用） | 未采用（本轮榜接口已够） |
| [JoeanAmier/TikTokDownloader](https://github.com/JoeanAmier/TikTokDownloader) | 17902 | 未声明 | 抖音采集工具（备用） | 未采用 |

> 采用边界：只取「内容获取」的接口与字段；**不采用** DRM 解密、解锁会员、设备池伪造。无逐字拷贝。

### 2.8 音乐点播平台）

| 项目 | ★ | 许可 | 用途 | 我们采用的部分 |
|---|---|---|---|---|
| [guohuiyuan/go-music-dl](https://github.com/guohuiyuan/go-music-dl) | 7049 | **AGPL-3.0** | 全网音乐搜索下载（网易/QQ/酷狗/酷我/咪咕/汽水/千千/B站/Spotify） | 只读平台覆盖与接口形状，**未拷贝代码** |
| [jitwxs/163MusicLyrics](https://github.com/jitwxs/163MusicLyrics) | 4269 | Apache-2.0 | 网易云/QQ/汽水 歌词获取 | 未实现（列为后续） |
| [enzeberg/tonzhon-music](https://github.com/enzeberg/tonzhon-music) | 1498 | MIT | 多平台 web 播放器 | 仅参考 |
| [CharlesPikachu/musicsquare](https://github.com/CharlesPikachu/musicsquare) | 945 | Apache-2.0 | Python 音乐搜索下载 | 仅参考 |
| [guanguans/music-dl](https://github.com/guanguans/music-dl) | 769 | MIT | PHP 搜索下载 CLI | 仅参考 |
| [Superheroff/musicapi](https://github.com/Superheroff/musicapi) | 211 | MIT | QQ/酷狗/网易云/酷我 **歌单 API** | 歌单接口形状（与我们实测一致） |
| [pdone/lx-music-source](https://github.com/pdone/lx-music-source) | 12349 | 未声明 | 洛雪音源脚本（各平台 search/url 适配） | 仅参考 |

> 本轮接口全部自行实现（`scripts/music_platforms.py`），无逐字拷贝；AGPL 项目只读未搬。

## 5. 音乐、歌词与封面（2026-12-07 新增，清单 S-6）

| 服务 | 许可 | 我们用了什么 | 落在何处 |
|---|---|---|---|
| [LRCLIB](https://lrclib.net) | CC0 / public domain | `GET /api/search?track_name=&artist_name=&duration=` 的歌词字段 `plainLyrics` / `syncedLyrics` | `server/crates/core/src/resolve/music.rs :: lyrics()`、`GET /api/v1/music/lyrics` |
| [MusicBrainz](https://musicbrainz.org) Web Service | 数据 CC0；使用需带 UA 且 ≤1 req/s | `GET /ws/2/release-group/?query=...&fmt=json` 取 release-group id | `music.rs :: cover()` |
| [Cover Art Archive](https://coverartarchive.org) | 各作品版权归原权利人 | `GET /release-group/<mbid>/front-500` 取封面地址 | `music.rs :: cover()`、`GET /api/v1/music/cover` |

> 三者都是**公开无鉴权**的服务，不涉及 GPL 代码；只调用接口，不拷贝实现。封面版权不在本项目，使用时自行确认。
> 修订（2026-12-07 调研）：歌词改用 `/api/get`（约 13 KB，`/api/search` 约 193 KB）；LRCLIB 的**数据许可未在文档中明示**，不要对外标 CC0。封面查询用 `releasegroup:`（`release:` 不是 release-group 的索引字段，会让 MusicBrainz 返回 503），并遵守 1 req/s 与可识别 UA。

### 5.1 调研参考（只借鉴结构与能力声明，未拷贝实现）

| 项目 | 许可 | 用途 | 方式 |
|---|---|---|---|
| [lyswhut/lx-music-desktop](https://github.com/lyswhut/lx-music-desktop) | Apache-2.0 | 「播放器自身不含音源、由用户选择源」的边界划分 | 仅思路 |
| [maotoumao/MusicFree](https://github.com/maotoumao/MusicFree) / [MusicFreePlugins](https://github.com/maotoumao/MusicFreePlugins) | AGPL-3.0 / GPL-3.0 | provider 能力声明与插件抽象 | 仅思路（GPL 系，未拷贝） |
| [listen1/listen1_chrome_extension](https://github.com/listen1/listen1_chrome_extension) | MIT | 各平台 web 接口形态对照 | 仅核对端点事实 |
| [metowolf/Meting](https://github.com/metowolf/Meting) | MIT | 统一 search/playlist/url 的接口分层 | 仅思路 |
| [Binaryify/NeteaseCloudMusicApi](https://github.com/Binaryify/NeteaseCloudMusicApi) | 未声明 | 网易云接口形态 | 仅核对（含登录态接口，已归档） |
| [jsososo/QQMusicApi](https://github.com/jsososo/QQMusicApi) | GPL-3.0 | QQ 接口与 cookie 依赖说明 | 仅阅读（未拷贝） |

> 酷我 `search.kuwo.cn/r.s` 与 `antiserver.kuwo.cn/anti.s` 的接口形态来自公开调用链观察，代码自行实现；不涉及签名逆向。

### 5.2 免费曲库与试听（2026-12-07 实测，均无需鉴权）

| 服务 | 鉴权 | 用途 | 落点 |
|---|---|---|---|
| [Internet Archive](https://archive.org/advancedsearch.php) | 无 | `advancedsearch` + `metadata` 取公版/CC 音频文件 | `music.rs :: archive`、`archive_file()` |
| [Openverse](https://api.openverse.org/v1/audio/) | 无（匿名有限流） | CC 音频聚合（含 Freesound），许可随响应返回 | `music.rs :: openverse` |
| [iTunes Search API](https://performance-partners.apple.com/search-api) | 无 key | 仅 30 秒试听（`previewUrl`），条款限定推广用途，不提供下载 | `music.rs :: itunes`（`download_allowed=false`） |
| [Jamendo](https://developer.jamendo.com/v3.0/tracks) | **需 client_id** | 未接入（约束：只做免费无鉴权接口） | 记录于 `catalog/music-platforms.yaml` |

> 酷我歌词：`https://m.kuwo.cn/newh5/singles/songinfoandlrc?musicId=<rid>`（2026-12-07 实测 200，`data.lrclist[]`；旧 `newlyric.kuwo.cn/newlyric.lrc` 返回 `TP=DENY REQUEST`，不可用）。

## 6. 请求头口径（清单 S-2）

按 [compliance.md](compliance.md) §9 的口径 A：解析层与转发层只发送「浏览器访问平台公开页面时会自然发送」的 Referer / Origin / UA。
各平台的策略登记在 `config/sources.d/30-live.yaml`、`50-music.yaml` 的 `request_profile`；不包含 Cookie、票据或自算签名（斗鱼 `auth=md5(rid+time)` 的依据见 compliance §9.1）。
