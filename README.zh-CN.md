# VIrigin — 适用于 vivo PD2141 的 VIrigin

[English](README.md) | 简体中文

<img src="docs/poster.png" alt="VIrigin —— 适合 vivo / iQOO / Xiaomi 机型的 Rust 恢复环境" width="100%">

VIrigin 是使用 Rust 从零编写的 recovery，不基于 TWRP，也不基于 AOSP 原生 recovery。仓库内置
23 个设备配置（`devices/*.toml`，含 Xiaomi 14、Redmi 8、vivo/iQOO 等），并不绑定单一机型；
本分支是 **vivo PD2141**（iQOO 8 Pro，型号 V2141A）的移植，并带有 **VIrigin** 界面：vivo Sans
字体、iQOO 字标、明暗两套主题，以及一个会说出自己跑在哪台机上的「关于本机」页。

版本号自建（v1.0.x），对应上游 kirklin/skyward v0.6.1 基线，见 [VERSION.md](VERSION.md)。

## 「关于本机」主图的版权

「关于本机」页面主图背景中的角色形象 **版权归 Adam001 所有**。使用或修改该形象需征得本人
同意。它不属于公开范畴，下方的许可证以及本仓库的其他任何内容都不构成对该形象的授权。

## VIrigin 能做什么

页面、页面驱动的那些设备节点、它写下去的安装包，都是 VIrigin 自己写的。菜单上有这些：

- **双系统。** 同一台手机上装第二套系统，从 VIrigin 打包并启动。两套之间切换只重写两个
  分区，其余不动。
- **解密。** 用锁屏密码解开 `/data`，前提是这台机的 keymaster 能被 VIrigin 接上。
- **安装。** 安装脚本可以用 `7za`、`zstd`、一个 `-p` 边读边吐的 `unzip`、关掉校验启动的
  `avbctl`，以及读写属性的 `resetprop`。分区镜像按内容判断去处：boot、init_boot、
  vendor_boot、recovery、dtbo、vbmeta 和整个 super 各归各的分区；erofs、ext4、f2fs 的
  镜像写进当前槽 super 里的任意逻辑分区，写之前先按镜像大小扩容，和 fastbootd 的做法
  一样；自己什么都不说的镜像，按文件名找分区，所以 `modem.img` 进 modem。sparse 格式
  边展开边写。有系统更新等着合并时，super 和它里面的逻辑分区不会被碰。
- **在线更新。** 系统本身和 VIrigin 自己，都在手机上更新。「高级」里的「官方固件」会打开
  vivo 官网的固件页面，下载完整包后回到「安装」刷入；自动查询官方 OTA 包并直接安装的
  协议还没有接通。
- **系统模块。** 「高级」里的「系统模块」读取 `/data/adb/modules`，按 KernelSU 的方式
  列出模块，可启用、禁用、标记卸载，也可撤销卸载标记。安全模式开关会让 KernelSU 在下次
  启动 Android 时禁用所有模块并跳过脚本。
- **备份与恢复。** 系统、应用、照片和 IMEI。备份可设 AES-256-GCM 密码加密（PBKDF2 派生
  密钥），恢复时输密码自动解密。也能读取 TWRP 的备份：旧的 nandroid 文件夹
  （`backup.yml` + tar 镜像）和新的 gzip 分片格式（`<分区>.win000` 起，带 `.info` 索引与
  `.sha2` 校验）都可以转换后恢复。
- **文件管理与终端。** 手机上的文件，手机上的 root shell。
- **连接电脑。** 走 USB 传文件、刷分区。
- **清除数据。** 每一个选项都先说明它会清掉什么。
- **替换官方 recovery。** 系统对 recovery 提的要求 VIrigin 都会应答，所以官方那个可以来回
  刷。
- **搜索。** 敲几个字母就能找到页面。
- **日志打包。** 一键把 recovery 日志归档到存储，方便反馈问题。
- **主题外置。** `/data/media/0/VIrigin/theme.json` 可以自定义每个页面的颜色。
- **高级工具。** 出问题时先来这里。
- **关于本机。** 电池健康度、充电循环次数这些读数。
- 重启到系统、recovery、fastboot、bootloader 或 EDL，以及切换槽位。
- 明暗两套主题。
- 15 种语言：简体中文、繁體中文、English、Türkçe、Русский、Українська、Español、
  Português (Brasil)、Bahasa Indonesia、Tiếng Việt、Deutsch、Français、Italiano、
  Polski、日本語。系统语言在支持之列就用系统语言，否则用英文。
- 手机里没有系统时，VIrigin 照样起得来。

## 在这台机上

已验证可用的：

- 从 recovery 分区启动，在屏幕上画出页面。触摸和两个按键（电源、音量上）都能操作。
- 熄屏后，触摸或任意按键都会点亮，而且没人碰的屏幕不会自己灭。
- 冷启动时 `/data` 解密并挂载，`/sdcard` 就是机主的存储，电池、充电、存储的读数来自手机
  自己的驱动。
- Wi-Fi 驱动、固件和厂商的 supplicant 都起来了，WLAN 页就是能和它对话的客户端。
- 振动马达用保留的那一条波形给出按键反馈。

还没做到的：

- **锁屏密码输不进去。** recovery 里 `keymaster@4.0/4.1` 不起服务，所以只有 vold 能在
  没有密码的情况下装设备密钥和用户密钥时 `/data` 才打得开，等同于没设锁屏的手机。
- 清 cache、MTP、装应用、sideload 和浏览器在这台机上还没验证。
- fastbootd 只能从菜单进。

验证了什么、怎么验的，在 [docs/pd2141.md](docs/pd2141.md)。

## 两个 Android 版本

同一个 recovery 程序既跑在原厂 Android 14 的机上，也跑在 Android 16 移植上。
两边的 vendor HAL 文件相同；不同的是打包时用的官方 recovery 底包，所以用
`-Android 14` 或 `-Android 16` 选对应的 ramdisk。`/data` 密钥是不是按版本存放，
从手机本身读出来，不做假设。单槽机没有更新需要合并，打开更新页会如实说明，
而不是把 recovery 结束掉。

## 更新

VIrigin 更新页问的是本仓库的 release，不是上游的：
`https://api.github.com/repos/Adam001-VioletIndigo/VIrigin/releases/latest`。
页面版式照系统自己的更新页来：版本号放大并带 New 标记，一张带色块的卡片，
底部一颗整宽按钮。给这台机发布的包要命名成
`skyward-<tag>-pd2141-<底包版本>.zip`，也就是 release 工作流给出的名字。

## 编译进去的是哪张「关于本机」主图

主图在编译界面时就定了，不是画页面时才选。`crates/skyward-ui/build.rs` 把选中的 PNG 复制
成 `$OUT_DIR/about-hero.png`，`pages.rs` 再用 `include_bytes!` 把它嵌进二进制。同一份源码
编两次，可以带两张不同的图，而二进制会告诉你它带的是哪一张。

默认是 `crates/skyward-ui/resources/images/Main_About.png`。两个环境变量可以改：

| 变量 | 作用 |
| --- | --- |
| `SKYWARD_ABOUT_IMAGE` | 直接指定图片，绝对路径，或相对 `crates/skyward-ui/`。优先级最高；文件不存在、或不是 8 位 RGB/RGBA 的 PNG，会直接编译失败，而不是退回默认图。 |
| `SKYWARD_ABOUT_ASSET_DIR` | 再多给一个找「按机型那张图」的目录，绝对路径，或相对 `resources/images/`。只有给 PD2141 编的构建才会读它。 |

`SKYWARD_MODEL`、`SKYWARD_DEVICE`、`SKYWARD_TARGET`、`PRODUCT`、`DEVICE`、
`TARGET_PRODUCT` 里任意一个说出了 PD2141，这次构建就算给 PD2141 编的：`pd2141`、
`pd2141a`、`2141`、`v2141a`、`iqoo8pro`，大小写和前后标点都无所谓。这样的构建会取
`resources/images/models/PD2141/2141_About.png`，只要那个文件在、且是合法 PNG；不在就
用 `Main_About.png`，不报错。本移植设的是 `SKYWARD_MODEL=PD2141`。

所以，本分支给这台机用的图：

```sh
SKYWARD_MODEL=PD2141 cargo ndk -t arm64-v8a --platform 30 build --release \
  -p skyward -p skyward-pack
```

换别人自己的图，任何机型都可以：

```sh
SKYWARD_ABOUT_IMAGE=~/my-hero.png cargo ndk -t arm64-v8a --platform 30 build \
  --release -p skyward -p skyward-pack
```

8 位 RGB 或 RGBA 的 PNG 都行。图会被缩放到主图卡片里，所以不要求特定尺寸。画这张图的 VIrigin 界面自 v1.0.4
起是所有构建的默认，不再需要单独的 feature。

## 构建

```sh
export SKYWARD_MODEL=PD2141
cargo ndk -t arm64-v8a --platform 30 build --release -p skyward -p skyward-pack
cargo ndk -t arm64-v8a --platform 30 build --release -p skyward-system-init --target-dir target/system-init
```

镜像是在手机自己的官方 recovery 上打包的，那份文件不在本仓库里：

```sh
target/aarch64-linux-android/release/skyward-pack recovery \
  --stock <官方 recovery 镜像> \
  --binary target/aarch64-linux-android/release/skyward \
  --system-init target/system-init/aarch64-linux-android/release/system-init \
  --config devices/pd2141.toml \
  --font crates/skyward-ui/resources/fonts/vivoSans-Bold.ttf \
  --font-license crates/skyward-ui/resources/fonts/vivoSans-License.txt \
  --mono crates/skyward-ui/resources/fonts/vivoSans-Bold.ttf \
  --mono-license crates/skyward-ui/resources/fonts/vivoSans-License.txt \
  --modules-dir <厂商内核模块> --trim --out skyward-pd2141.img
```

vivo Sans Bold 和 vivo 自己的授权文本随仓库分发，在
`crates/skyward-ui/resources/fonts/`，与 vivo 发布的文件逐字节一致，未经修改；
来源见 [PROVENANCE.md](crates/skyward-ui/resources/fonts/PROVENANCE.md)。厂商内核
模块仍来自手机固件，不在本仓库里。

## 刷入

只刷 recovery 分区，并且先留着官方镜像以便刷回：

```sh
adb reboot bootloader
fastboot -s <序列号> flash recovery skyward-pd2141.img
fastboot reboot
# 等系统起来，然后
adb reboot recovery
```

`fastboot reboot recovery` 在这台机上不管用，bootloader 会停在原地。VIrigin 的 adb 是不需要
手机上确认的 root shell；手机不是自己的，就别插线。

## 许可

VIrigin 本体是 [GPL-3.0-or-later](LICENSE)。本分支的 VIrigin 部分是
[AGPL-3.0-or-later](LICENSE-AGPL-3.0)，两者合起来时两份义务都适用。vivo Sans 字体、
厂商内核模块，以及上面点名了角色形象的那张图，各自按自己的条款走。

## 致谢

VIrigin 由 Kirk Lin 编写，见 [kirklin/skyward](https://github.com/kirklin/skyward)，本分支
基于 v0.5.2。PD2141 移植和 VIrigin 界面是 Adam001 的。界面文字使用 vivo 自己的 vivo Sans
Bold，按 vivo 的字体授权使用。
