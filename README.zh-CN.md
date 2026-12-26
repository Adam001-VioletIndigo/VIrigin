# VIrigin — 适用于 Android 手机通用的 VIrigin recovery

[English](README.md) | 简体中文

<img src="docs/poster.png" alt="关于本机页面的主图：蓝色天空上的 VIrigin 字标" width="100%">

上图是 recovery「关于本机」页面的主图。**图中背景里的角色形象版权归 Adam001 所有。**
使用或修改该形象需征得本人同意。它不属于公开范畴，下方的许可证以及本仓库的其他任何内容
都不构成对该形象的授权。

VIrigin 是使用 Rust 从零编写的 recovery。它不为某一款手机而生：`devices/` 目录描述了它
打包适配的每一个机型，同一套程序会针对其中每一台编译。界面是 **VIrigin**：vivo Sans
字体、明暗两套主题，以及一个会说出自己跑在哪台机上的「关于本机」页。

## VIrigin 能做什么

页面、页面驱动的那些设备节点、它写下去的安装包，都是 VIrigin 自己写的。菜单上有这些：

- **双系统。** 同一台手机上装第二套系统，从 VIrigin 打包并启动。两套之间切换只重写两个
  分区，其余不动。
- **解密。** 在 keymaster 能被 VIrigin 访问到的手机上，`/data` 用锁屏密码打开。
- **安装。** 安装脚本带有 `7za`、`zstd`、一个边读边把镜像流出的 `unzip`、关闭校验启动
  检查的 `avbctl`，以及读写属性的 `resetprop`。分区镜像按内容分流：boot、init_boot、
  vendor_boot、recovery、dtbo、vbmeta 和整个 super 各归各的分区；erofs、ext4 或 f2fs
  镜像先按镜像大小把 super 里的逻辑分区建出来（fastbootd 的做法）再写入；对自己一无所
 知的镜像按文件名落位，`modem.img` 进 modem。Sparse 镜像在写入时展开。系统更新等
  待合并期间，super 和其中的逻辑分区不会被碰。
- **在线更新。** 从手机上更新系统和 VIrigin 本身。「高级」里的官方固件会打开厂商自己的
  固件页面，整包下载后从「安装」刷入。
- **系统模块。** 「高级 → 系统模块」读取 `/data/adb/modules`，列出 KernelSU 风格的
  模块，支持启用、停用、重启卸载与撤销。安全模式让 KernelSU 在下一次 Android 启动时
  停用全部模块并跳过其脚本。
- **备份与还原。** 系统、应用、照片和 IMEI。增量备份跳过父备份里已有的内容，备份也可
  以落到 WebDAV 服务器上。
- **文件管理与终端。** 手机上的文件，以及一个 root shell。
- **连接电脑。** 通过 USB 访问文件与分区。
- **清除数据。** 每一项在清除之前都会说明它要清什么。
- **替换官方 recovery。** VIrigin 应答系统对 recovery 的请求，官方镜像可以随时刷回。
- **搜索。** 敲几个字母就能找到页面。
- **高级。** 出问题时的工具箱。
- **关于本机。** 电池健康度和充电循环数都在读数里。
- 重启到系统、recovery、fastboot、bootloader 或 EDL，以及切换槽位。
- 明暗两套主题。
- 15 种语言：简体中文、繁體中文、English、Türkçe、Русский、Українська、Español、
  Português (Brasil)、Bahasa Indonesia、Tiếng Việt、Deutsch、Français、Italiano、
  Polski、日本語。VIrigin 以系统语言中它说的那种启动，否则以英文。
- VIrigin 可以在没有系统的手机上启动。

## 已适配设备

| 品牌 | 机型 | 代号 | 已测试 |
| --- | --- | --- | --- |
| vivo | V2141A（iQOO 8 Pro） | PD2141 | ✅ 真机验证 |
| Xiaomi | Xiaomi 13 | fuxi | 仅构建 |
| Xiaomi | Xiaomi 13 Pro | nuwa | 仅构建 |
| Xiaomi | Xiaomi 13 Ultra | ishtar | 仅构建 |
| Xiaomi | Xiaomi 14 | houji | 仅构建 |
| Xiaomi | Xiaomi 14 Pro | shennong | 仅构建 |
| Xiaomi | Xiaomi 14 Ultra | aurora | 仅构建 |
| Xiaomi | Xiaomi 15 | dada | 仅构建 |
| Xiaomi | Xiaomi 15 Pro | haotian | 仅构建 |
| Xiaomi | Xiaomi 15 Ultra | xuanyuan | 仅构建 |
| Xiaomi | Xiaomi 17 | pudding | 仅构建 |
| Xiaomi | Xiaomi 17 Pro | pandora | 仅构建 |
| Xiaomi | Xiaomi 17 Pro Max | popsicle | 仅构建 |
| Xiaomi | Xiaomi 17 Max | byron | 仅构建 |
| Xiaomi | Xiaomi 17 Ultra | nezha | 仅构建 |
| Redmi | REDMI K60 Pro | socrates | 仅构建 |
| Redmi | REDMI K80 | zorn | 仅构建 |
| Redmi | REDMI K80 Pro | miro | 仅构建 |
| Redmi | REDMI K90 | annibale | 仅构建 |
| Redmi | REDMI K90 Pro Max | myron | 仅构建 |
| Redmi | REDMI K90 Ultra | warsaw | 仅构建 |
| Redmi | REDMI K100 Pro | athens | 仅构建 |
| Redmi | REDMI K100 Pro Max | songyuan | 仅构建 |
| Lenovo | TB330FU | TB330FU | 仅构建 |

「✅ 真机验证」表示已在实机上验证；「仅构建」表示 `devices/` 里有该机型的配置、
发布工作流会打包镜像，但还没有人在实机上检验过——欢迎反馈与修复。添加一台新手机
只需要一份它自己的 `devices/<device>.toml`，描述官方 recovery 与分区布局即可。

## 更新

VIrigin 的更新页询问的是本仓库的 releases，而不是上游的：
`https://api.github.com/repos/Adam001-VioletIndigo/VIrigin/releases/latest`。
布局跟随系统自己的更新页：大号的版本号配 New 徽标、一张带颜色圆点的卡片、一个通宽的
按钮。发布工作流给每个 zip 以它的 tag、机型与底包命名的文件名。

## 关于页主图是怎么编译进去的

主图在编译界面时选定，而不是在画页面时。`crates/skyward-ui/build.rs` 把选中的 PNG 复制
到 `$OUT_DIR/about-hero.png`，`pages.rs` 用 `include_bytes!` 嵌入这个文件。同一份源码的
两次构建可以带两幅不同的图，二进制自己会说明它带的是哪一幅。

默认是 `crates/skyward-ui/resources/images/Main_About.png`。两个环境变量可以改变它：

| 变量 | 作用 |
| --- | --- |
| `SKYWARD_ABOUT_IMAGE` | 直接指定图片，绝对路径或相对 `crates/skyward-ui/` 的路径。它的优先级最高；文件不存在或 PNG 不是 8 位 RGB/RGBA 时构建直接失败，而不是回退到默认。 |
| `SKYWARD_ABOUT_ASSET_DIR` | 按机型找图的另一个位置，绝对路径或相对 `resources/images/` 的路径。 |

当 `SKYWARD_MODEL`、`SKYWARD_DEVICE`、`SKYWARD_TARGET`、`PRODUCT`、`DEVICE` 或
`TARGET_PRODUCT` 以机型配置的方式命名了机型时，这次构建就是该机型的构建。此时若
`resources/images/models/<机型>/<图片>.png` 存在且是合法 PNG 就用它，否则用
`Main_About.png`，不会报错。

某机型自己的图：

```sh
SKYWARD_MODEL=<model> cargo ndk -t arm64-v8a --platform 30 build --release \
  -p skyward -p skyward-pack --features skyward/vi
```

任何手机上的任何人的图：

```sh
SKYWARD_ABOUT_IMAGE=~/my-hero.png cargo ndk -t arm64-v8a --platform 30 build \
  --release -p skyward -p skyward-pack --features skyward/vi
```

任何 8 位 RGB 或 RGBA 的 PNG 都可以。它会被缩放到主图卡片，不必是特定尺寸。图由
VIrigin 界面绘制，也就是 `vi` feature；没有它的构建仍会嵌入一张主图但从不显示。

## 编译

```sh
cargo ndk -t arm64-v8a --platform 30 build --release -p skyward -p skyward-pack --features skyward/vi
cargo ndk -t arm64-v8a --platform 30 build --release -p skyward-system-init --target-dir target/system-init
```

镜像打在手机自己的官方 recovery 之上，官方 recovery 不在本仓库里：

```sh
target/aarch64-linux-android/release/skyward-pack recovery \
  --stock <官方 recovery 镜像> \
  --binary target/aarch64-linux-android/release/skyward \
  --system-init target/system-init/aarch64-linux-android/release/system-init \
  --config devices/<device>.toml \
  --font crates/skyward-ui/resources/fonts/vivoSans-Bold.ttf \
  --font-license crates/skyward-ui/resources/fonts/vivoSans-License.txt \
  --mono crates/skyward-ui/resources/fonts/vivoSans-Bold.ttf \
  --mono-license crates/skyward-ui/resources/fonts/vivoSans-License.txt \
  --modules-dir <厂商模块目录> --trim --out skyward-<device>.img
```

vivo Sans Bold 与 vivo 的字体协议随仓库发布在
`crates/skyward-ui/resources/fonts/`，与 vivo 分发的逐字节一致；见
[PROVENANCE.md](crates/skyward-ui/resources/fonts/PROVENANCE.md)。厂商模块仍来自手机
的固件，不在本仓库里。

## 刷入

只刷 recovery 分区，并且务必保留官方镜像以便刷回：

```sh
adb reboot bootloader
fastboot -s <序列号> flash recovery skyward-<device>.img
fastboot reboot
# 等系统起来，然后
adb reboot recovery
```

VIrigin 的 adb 是一个不需要在手机上授权的 root shell；手机不是你的时候，请拔掉数据线。

## 许可证

Skyward 是 [GPL-3.0-or-later](LICENSE)。本分支中的 VIrigin为
[AGPL-3.0-or-later](LICENSE-AGPL-3.0)，两条义务对合并后的作品同时适用。vivo Sans
字体、厂商模块以及上文提到的角色形象保留各自的条款。

## 致谢

Skyward 由 Kirk Lin 所作 —— [kirklin/skyward](https://github.com/kirklin/skyward)，
本分支基于 v0.5.2。移植与 VIrigin 界面出自 Adam001。界面文字使用 vivo Sans Bold，
vivo 自家的字体，依 vivo 的字体协议发布。
