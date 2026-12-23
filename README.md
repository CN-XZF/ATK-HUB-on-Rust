# ATK Hub Rust 0.6.0 简体中文版

用于配置 ATK 和 VXE 外设的 Windows 10/11 和 Linux 原生应用。界面使用 Rust 和 `egui` 实现，通过 Windows HID 或 Linux `hidraw` 与设备通信。

![ATK Hub Rust 0.6.0 上游界面预览](assets/preview.png)

## 0.6.0 界面

- 石墨色背景和卡片，搭配橙色强调色与状态指示灯。
- 已连接设备位于侧边栏上方。固件、显示屏、音频、游戏配置、备份和诊断工具位于下方。
- 设备编辑器提供设备预览、设置标签、指标卡片、回报率和 DPI 档位切换，以及键盘布局与单键 RGB 编辑。
- 键程图显示触发行程、死区和快速触发范围。N9 V2 耳机提供可交互的 10 段均衡器图。

## 支持的设备

ATK Hub 3.2.33 的 Windows 设备目录包含 530 条 HID 匹配规则，覆盖 529 组 VID/PID。这些规则用于识别设备型号和接口，也覆盖官方应用识别的其他厂商 VID。可配置的功能取决于设备协议、型号和固件。

| 协议 | Rust 版支持的功能 |
| --- | --- |
| COMPX | 支持 ATK X1、F1、A9、U2、VXE R1 等目录内设备的有线连接或接收器。可设置回报率、DPI、传感器、按键、板载宏及配置，并进行配对。使用标准 RGB 的接收器支持灯光控制。 |
| BitMouse | 支持兼容 ATK 和 VXE 设备的状态、固件版本、电量、回报率、DPI、配置和配对。DPI 范围取决于传感器 CID/MID。兼容的有线鼠标支持写入未加密的 FWATKPAK 固件包。 |
| HFD | 支持 ATK A87 PRO、A87 Ultra（`373B:1231`）、A98 和 A98 Pro 的键盘设置、单键 RGB、按键层、配置和宏编辑。A98 使用独立布局。 |
| Bityuan | 支持读取固件版本和配置灯光。104 条具有已知矩阵的目录记录支持触发行程和快速触发。部分固件还支持死区和主层 RS/SOCD 按键配对。 |
| EVision / EVision V2 | 支持 VXE V75 Pro、YOGO Q75、YOGO 75 和 75 PRO 等型号的固件版本和灯光读取。VXE V75 PRO 还支持回报率、键盘模式和休眠计时设置。EVision V2 支持读取无线接口电量。 |
| Holtek | 固件版本、电量、回报率、当前 DPI 档位、配置和配对。 |
| Bolutek | ATK N9 V2 Ultimate、Pro 和 Ultra 的硬件均衡器与耳机设置。 |
| NearLink | 读取目录所列 NearLink 接口上的鼠标固件版本和电量。 |
| 其他协议 | 能识别目录中的 AXE、Prism 等设备。具体设置请在官方 ATK Hub 中调整。 |

设备目录覆盖 43 个 VXE HID 接口和 5 个 MAD R 接口。R1、R2 SE、V3、X3、MAD R 鼠标和兼容接收器使用 COMPX 或 BitMouse，兼容的 VXE 键盘使用 EVision。

程序根据 USB 名称和设备目录判断接收器品牌。ATK 和 VXE 可能使用相同的 VID，当资料不足时品牌显示为未知。通过 CID/MID 识别的鼠标单独显示，所以 ATK 接收器可能与 VXE 鼠标同时出现。

程序内置 106 张鼠标、键盘、耳机、手柄和接收器图片，可离线显示。没有确认图片的型号使用类别图标，接收器则可显示带品牌的示意图。共用 VID/PID 的设备按具体型号名称选图。

上游使用 A87 PRO 和 8K Dongle 验证了设备检测，并在 A87 PRO 上验证了单键 RGB 读取与配置导出。BitMouse 刷写、VXE 屏幕、Bityuan 设置和 NearLink 需要相应硬件做实机验证。

| 设备 | USB VID:PID | 功能 |
| --- | --- | --- |
| ATK A87 PRO | `373B:111F`、`373B:111E` | 电量、固件、按键与徽标灯光、回报率、模式及休眠计时。「键盘按键」页支持四层按键功能、宏槽位编辑和按键测试。有线标识 `111E` 来自目录，实机测试使用 `111F`。 |
| ATK Mouse 8K Dongle | `373B:101B` | 接收器灯光、鼠标电量和固件、回报率、X/Y 轴 DPI、按键功能、传感器设置、12 个板载宏槽位和游戏配置。上游用 ATK X1 PRO 验证了基础设置。 |
| ATK Wireless Charging-S | `373B:1342` | 预览 PNG、JPEG 和 BMP 图片，并以 RGB565 写入启动和休眠画面。读取功能取决于固件版本。 |
| VXE V75 PRO | 有线 `320F:5055`，接收器 `320F:5088` | 键盘设置和灯光。有线连接支持同步屏幕时钟和写入三张 320 × 172 静态壁纸。写入会替换旧的静态和动态壁纸。 |
| ATK N9 V2 Ultimate、Pro、Ultra | `373B:1261/1262`、`373B:12D3/12D4`、`373B:12D5/12D6` | 电量、固件、空间音频、麦克风监听、计时、提示音和硬件均衡器。 |

插拔 USB 外设会刷新设备列表。「重新读取」可更新鼠标状态和设置。点击「应用」写入更改后，应用会重新读取写入的值。

## 功能说明

- **键盘宏**。A87 PRO 支持将 HID 按键和延迟序列写入板载内存。宏槽位接受点按、单独按下和释放、延迟以及十六进制键码。固件报告受支持的重复模式时可以编辑该模式。按键测试以应用窗口中的输入为准。
- **鼠标宏**。COMPX 编辑器可在 ATK Hub 活动窗口中录制键盘、鼠标和滚轮操作。录制内容追加到草稿，点击「写入槽位」保存到鼠标。
- **Lua 宏**。COMPX 和 HFD 编辑器可以将 `.lua` 脚本转换为板载宏草稿。两者支持 `tap`、`down` 和 `up`，鼠标另支持 `scroll`，键盘另支持 `wait`。按键操作使用键名及毫秒延迟，例如 `for i = 1, 3 do tap("A", 25) end`。脚本在受限环境中执行，无法访问文件、网络或 Windows 输入接口。
- **游戏配置**。按游戏可执行文件的完整路径关联鼠标板载配置或 N9 V2 耳机的均衡器模式。Windows 和 X11 可在游戏获得焦点时应用关联，Wayland 可点击「应用」。数据保存在 Windows 的 `%LOCALAPPDATA%\ATK Hub Rust\games.json` 或 Linux 的 `${XDG_DATA_HOME:-~/.local/share}/atk-hub-rs/games.json`。
- **固件**。工具页可以验证制造商提供的未加密 BitMouse FWATKPAK 固件包，并向匹配的有线鼠标写入固件。COMPX 支持查看标头和验证合并包的校验和。加密包和其他格式请使用 ATK 官方更新中心。
- **备份**。可导出 JSON、检查配置并恢复到兼容设备。兼容 HFD 键盘还可读取官方类型为 10 的 `.bin` 文件，导入键盘设置、普通按键功能、单键灯光和兼容的板载宏。复杂动作需通过官方 ATK Hub 导入。HFD 可在「灯光」页读取、编辑并显示「自定义图案」。
- **云同步**。可向 OneDrive 等客户端的同步文件夹保存独立配置副本，并在另一台电脑上读取最新副本。
- **音频**。可调整系统音量和静音。Windows 上的 THX 面板可管理 N9 V2 Ultimate 的主效果、空间音频和预设，需安装并运行官方 THX 驱动服务。
- **诊断**。标题和侧边栏显示应用版本。诊断日志记录版本、USB 标识和操作结果，可以导出。Windows 日志路径为 `%LOCALAPPDATA%\ATK Hub Rust\atk-hub.log`，Linux 路径为 `${XDG_DATA_HOME:-~/.local/share}/atk-hub-rs/atk-hub.log`。存在 `portable.flag` 时，日志写入程序旁的 `data` 文件夹，并保留一个轮换后的旧日志。

ATK 云账户、其他固件格式、官方 Lua 脚本 API、扩展 THX 设置、DKS 等磁轴模式、动态壁纸及其他显示屏和协议仍需使用官方应用。

## 构建与运行

### Windows

安装 Rust stable 和 Visual Studio C++ Build Tools 后，在项目目录执行：

```powershell
cargo build --release --locked
.\target\release\atk-hub-rs.exe
```

双击编译好的简体中文 EXE 即可运行。若要将游戏配置和日志保存在程序旁的 `data` 文件夹，在程序所在目录新建 `portable.flag`。迁移时可将原来的 `games.json` 复制到该文件夹，并检查其中的游戏路径是否适用于新电脑。

Windows 安装脚本会为当前用户安装应用并按系统架构选择 x64 或 x86，可在 Windows 应用设置中卸载。构建安装程序需要 MinGW、对应 Rust 目标和 NSIS 3.11：

```powershell
cargo build --release --locked --target x86_64-pc-windows-gnu
cargo build --release --locked --target i686-pc-windows-gnu --target-dir target/x86-build
New-Item -ItemType Directory -Path dist -Force
makensis /INPUTCHARSET UTF8 installer/ATKHub.nsi
```

### Linux

构建需要 Rust stable、C 编译器、`pkg-config` 以及 libudev 和 Wayland 开发头文件。运行需要支持 OpenGL 的 Wayland 或 X11 桌面。

- Arch Linux：`base-devel systemd-libs wayland libglvnd libxkbcommon-x11`
- Debian / Ubuntu：`build-essential pkg-config libudev-dev libwayland-dev libgl1 libegl1 libxkbcommon-x11-0`

文件对话框依赖 `xdg-desktop-portal` 和对应桌面后端，或 `zenity`。控制系统声音需安装 `pactl`（Arch 的 `libpulse` 或 Debian / Ubuntu 的 `pulseaudio-utils`），并运行 PulseAudio 或带 `pipewire-pulse` 的 PipeWire。

```sh
cargo build --release --locked
./target/release/atk-hub-rs
```

如果用户没有访问兼容外设 `hidraw` 接口的权限，可安装目录中 VID/PID 对应的 udev 规则。`uaccess` 会向当前活动的本地会话授予权限。加载规则后请重新连接设备。

```sh
sh installer/linux/generate-udev-rules.sh > target/70-atk-hub.rules
sudo install -m 0644 target/70-atk-hub.rules /etc/udev/rules.d/70-atk-hub.rules
sudo udevadm control --reload-rules
```

Arch Linux 及兼容系统可以构建包含应用、启动器和访问规则的软件包，安装后请重新连接外设：

```sh
sh installer/linux/build-arch-package.sh
sudo pacman -U dist/atk-hub-rs-0.6.0-1-x86_64.pkg.tar.zst
```

推送 `v*` 标签或手动运行 GitHub Actions 中的 **Linux Release** 工作流，可生成 Linux x86_64 便携压缩包和 Arch 软件包，并将它们附加到对应版本。

### 开发模式

```sh
cargo run --locked
cargo run --locked -- --devices
cargo run --locked -- --devices --key-colors
```

`--devices` 检查已连接设备和可读取的设置。`--key-colors` 额外读取兼容 HFD 键盘的单键灯光。

[设备图片来源](assets/device-photos.tsv) · [Source Sans 3 字体许可](assets/source-sans-license.txt) · [Noto Sans SC 字体许可](assets/noto-sans-sc-OFL.txt)
