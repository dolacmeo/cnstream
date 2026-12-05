# scripts/probes/

> 探路脚本归档（一次性）。主流程不依赖这里任何文件。

这些脚本是记录「某个接口/平台是怎么试出来的」的过程证据：

- `gh_*.py`：GitHub 搜索/取文件的临时助记脚本
- `*_probe*.py` / `round*_probe*.py`：平台接口探测
- `migu_impl*.py` / `migu_*.py`：咪咕取流的多轮尝试（最终实现已并入 `scripts/live_platforms.py`）
- `huya_*` / `laifeng_*` / `kugou_*` / `showself_*` / `sixroom_impl.py` / `huajiao_impl.py`：各平台探路

保留原因：可复现「为什么这条接口能用」，也方便以后平台改版时对照。
清理策略：确认结论已写入 `docs/` 后，可整目录删除，不影响采集。
