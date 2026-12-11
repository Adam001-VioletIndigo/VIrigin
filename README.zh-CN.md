# VIrigin — 适用于 vivo PD2141 的 Skyward

[English](README.md) | 简体中文

<img src="crates/skyward-ui/resources/images/Main_About.png" alt="关于本机页面的主图：蓝色天空上的 VIrigin 字标" width="100%">

上图是 recovery「关于本机」页面的主图。**图中背景里的角色形象版权归 Adam001 所有。**
使用或修改该形象需征得本人同意：它不属于公开范畴，下方的许可证以及本仓库的其他任何内容
都不构成对该形象的授权。

Skyward 是使用 Rust 从零编写的 recovery。本分支是 **vivo PD2141**（iQOO 8 Pro，
型号 V2141A）的移植，并带有 **VIrigin** 界面：vivo Sans 字体、iQOO 字标、明暗两套
主题，以及一个会写明所运行机型的「关于本机」页面。

## 在这台手机上能做什么

- 从 recovery 分区启动，把页面画在屏幕上；触摸和两个实体键（电源、音量上）都能操作。
- 息屏后触摸或任意按键都能点亮；没被碰过的屏幕不会自己熄灭，放在一边的手机不会看起来
  像卡死了。
- 冷启动时 `/data` 解密并挂载，`/sdcard` 就是机主自己的存储；电量、充电、存储读数都来自
  手机自己的驱动。
- Wi-Fi 驱动、固件和厂商 supplicant 都能起来，WLAN 页面是能跟它通信的那个客户端。
- 振动马达会播放它保留的那一段波形，作为点击反馈。

## 还做不到的

- **无法输入锁屏密码。** recovery 里 `keymaster@4.0/4.1` 注册不上服务，所以 `/data`
  只在 vold 能免密码安装设备密钥和用户密钥的情况下才打得开——也就是没有锁屏密码的手机。
- 清缓存、MTP、安装包、侧载和浏览器在这台机器上都还没验证。
- fastbootd 只能从菜单进入。

验证了什么、怎么验证的，见 [docs/pd2141.md](docs/pd2141.md)。

## 构建

「关于本机」的主图是在编译界面时选定的：构建时被告知目标机型是 PD2141，就会打包专用图；
没有告知则打包默认图。`SKYWARD_MODEL` 就是那个「告知」。

```sh
export SKYWARD_MODEL=PD2141
cargo ndk -t arm64-v8a --platform 30 build --release -p skyward -p skyward-pack --features skyward/vi
cargo ndk -t arm64-v8a --platform 30 build --release -p skyward-system-init --target-dir target/system-init
```

镜像是在手机自己的原厂 recovery 之上打包的，原厂镜像不在本仓库里：

```sh
target/aarch64-linux-android/release/skyward-pack recovery \
  --stock <原厂 recovery 镜像> \
  --binary target/aarch64-linux-android/release/skyward \
  --system-init target/system-init/aarch64-linux-android/release/system-init \
  --config devices/pd2141.toml \
  --font <vivo Sans Bold> --font-license <其许可协议> \
  --mono <vivo Sans Bold> --mono-license <其许可协议> \
  --modules-dir <厂商内核模块> --trim --out skyward-pd2141.img
```

vivo Sans 字体和厂商内核模块都来自手机自己的固件，同样不在本仓库里。

## 刷入

只写 recovery 分区，并且要留着原厂镜像以便刷回：

```sh
adb reboot bootloader
fastboot -s <序列号> flash recovery skyward-pd2141.img
fastboot reboot
# 等系统起来后
adb reboot recovery
```

这台手机上不能用 `fastboot reboot recovery`：bootloader 会停在那里不动。Skyward 的
adb 是无需授权的 root shell；手机不是自己的时候请拔掉数据线。

## 许可证

Skyward 本体是 [GPL-3.0-or-later](LICENSE)。本分支中的 VIrigin 工作是
[AGPL-3.0-or-later](LICENSE-AGPL-3.0)，两者对合并后的作品同时适用。vivo Sans 字体、
厂商内核模块，以及上文点名的角色形象，各自保留其自身条款。

## 致谢

Skyward 由 Kirk Lin 编写（[kirklin/skyward](https://github.com/kirklin/skyward)，
本分支基于 v0.5.2）。PD2141 移植与 VIrigin 界面由 Adam001 完成。界面文字使用 vivo
官方的 vivo Sans Bold，遵循 vivo 的字体协议。
