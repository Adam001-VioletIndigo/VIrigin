# 版本对照（PD2141 移植线）

本仓库使用自建版本号，不复用上游版本号。每个版本记录其合并的上游基线。

| 本仓库版本 | 日期 | 对应上游基线 | 说明 |
|---|---|---|---|
| 1.0.0 | 2026-12-19 | kirklin/skyward `v0.6.1`（origin/main `99785c2`，基点 f1a8297 = v0.5.2，共 29 个提交） | �个自版本号发布；A14/A16 镜像基于此 |
| 1.0.1 | 2026-12-19 | 同上 `v0.6.1` | 目录/设备内路径 skyward→virigin 重命名修复；cpio 条目改名 |
| 1.0.2 | 2026-12-20 | 同上 `v0.6.1` | 浏览器 span 级富文本（标题/粗体/内联链接/列表） |
| 1.0.3 | 2026-12-20 | 同上 `v0.6.1` | 备份 AES 加密、日志打包、主题外置加载、iQOO 编译选项 |
| 1.0.4 | 2026-12-20 | 同上 `v0.6.1` | 仅保留 VIrigin 风格；Skyward 主题族删除；vi 编译特性移除 |

## 1.0.0 合并说明

**采用上游（v0.5.2 → v0.6.1）：**
- `crates/skyward-ui/locales/` 全部语言新文案（上游为基底，回放本地独有表 `[browser]`/`[module]`
  与缺失键，补 `[confirm].reboot_safe`、`[search.keys].browser`）
- `crates/skyward-vab`（`slot_rooms` 等，并回移植 `mount_outside`）
- `crates/skyward-lp`（`Metadata::room`）、`crates/skyward-preview`
- 许可改为 AGPL-3.0-or-later（与上游 0.6.x 一致）

**保留本地交付实现（上游同文件重构未采用，列入待回放）：**
- `skyward-crypto`（A14 CE 解密 HIDL keymaster 4.1 exportKey 路线；上游 `refused`/`NotOpened` 错误细分待回放）
- `skyward/src/{decrypt,main,wipe,wlan,input}.rs`（touch.log/心跳诊断、ask_for_adb 唤醒、PD2141 haptics、browser worker）
- `skyward-info`（`with_design_of` 双电芯设计容量；上游 `DeviceInfo` Option 化重构待回放）
- `skyward-sys/usb.rs`（上游 adb/mtp 独立开关待回放）
- `skyward-ui/src` 全部（VIrigin/VIrigin 双品牌 Style 层、vivo Sans 字体）
- `skyward-net`、`skyward-install`（上游 `saved`/`Next`/`Tries` 等随上述待回放）

**版本号规则：** workspace `version` 从 1.0.0 起为本移植线自建版本，向上递增；
每发布一个版本在本表追加一行，记录其合并的上游 tag/commit 基线。
上游原版本号（如 0.6.1）不在本仓库出现。
