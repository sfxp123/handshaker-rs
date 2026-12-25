# HandShaker Rust

[![build-windows](https://github.com/sfxp123/handshaker-rs/actions/workflows/build-windows.yml/badge.svg)](https://github.com/sfxp123/handshaker-rs/actions/workflows/build-windows.yml)
[![License: MIT](https://img.shields.io/badge/License-MIT-blue.svg)](LICENSE)

用 **Rust** 重写的类 HandShaker 桌面手机助手：复刻经典的分栏文件管理与圆图标主页交互，底层采用 **ADB（文件与设备管理）+ scrcpy 5.2 协议（实时投屏与操控）**，**手机端不需要安装任何 APK 或后台服务**。

> 非官方第三方开源项目，与 Smartisan / 锤子科技无关。界面布局与交互逻辑参考经典 HandShaker 及社区维护项目 [rianlu/handshaker-windows-maintained](https://github.com/rianlu/handshaker-windows-maintained)，代码为全新 Rust 实现，全部图标由 `scripts/generate_icons.py` 原创生成。

## 功能一览

- **主页与存储分析**：存储分段色条（图片视频 / 音乐 / 应用及其他 / 剩余空间）、设备信息与 8 个圆图标快捷入口。
- **相册时间轴（类 OPPO 相册体验）**：
  - 默认「时间轴」视图，优先按 MediaStore `date_taken` **拍摄日期**分组（缺失时回退文件修改时间），显示「今天 / 昨天 / 具体日期 + 星期 + 张数」。
  - **「日 / 月 / 年」三级缩放视图**：日视图连续浏览大图磁贴 + 日期分组，月视图 3 图拼图卡片、年视图大图年份卡片，点击卡片逐级下钻（支持一键「返回全部时间」）。
  - **右侧年份时间轴滑轨**：支持点击/拖动快速跳转任意时间段，悬停与拖动时显示浮动日期气泡。
  - **多选与预览**：单击查看原图大图（支持方向键左右切换、`Esc` 关闭），点右上角圆圈或 `Ctrl+点击` 多选，支持 `Shift+点击` 区间多选、鼠标拖动框选、`Ctrl+A` 全选与「选择本日」整组选择，支持导入、导出、按 `Del` 键删除；缩略图采用居中方形裁剪 + 圆角透明蒙版 + 按设备隔离的本地磁盘缓存。
- **音乐与视频**：分类列表与**「列表 / 图标」图标网格视图**（视频带首帧缩略图与时长角标，音乐彩色图标卡片），支持**视频预览弹窗**（H.264 本地解码首帧画面直接显示，H.265/HEVC 等显示编码、分辨率、时长封面卡，可一键调用系统播放器观看，小文件自动本地缓存秒开）、时长/大小/日期排序、导出到本地缓存后调用系统默认播放器打开。
- **全部文件**：面包屑导航、路径直达、列表/图标视图切换，新建文件夹、重命名、上传（支持中文路径）、下载、删除，支持文件拖入窗口导入；内置手机内**复制 / 剪切 / 粘贴**（按钮、右键菜单与 `Ctrl+C` / `Ctrl+X` / `Ctrl+V` 快捷键，支持跨目录移动文件与整个文件夹、重名自动编号防覆盖、防自身套娃移动、剪切置灰标记、一键「粘贴到此文件夹内」）。
- **Windows 式多选与键盘操作**：文件（列表/图标）、图片（时间轴/全部/相册内）、音乐与视频列表统一支持**鼠标拖动框选**、**`Shift` 区间连选**、**`Ctrl+点击` 多选**、`Ctrl+A` 全选当前视图、`Esc` 取消选择；选中后按 **`Del` 键删除**（弹出防误删确认框，`Enter` 确认 / `Esc` 取消，不进入回收站提示与文件夹数量提醒）。
- **窗口大小调整与界面缩放**：无边框窗口支持按住**四边与四角拖动缩放**（右下角带缩放斜纹把手），支持 **`Ctrl+滚轮`**、`Ctrl + - / =`、`Ctrl + 0` 对**整个界面**做 80%～160% 缩放，也可在「设置」中拖动滑块调节，缩放比例自动记忆。
- **多设备同时连接、一键切换**：
  - USB 与多台无线 ADB 手机**同时保持在线连接**，互不断开；侧栏与标题栏顶部居中显示设备胶囊，实时显示在线台数。
  - 点击顶部设备胶囊弹出**设备切换面板**，一键切换到另一台手机；面板内可直接输入 `IP:端口` **添加另一台无线手机**，无需先断开当前手机。
  - **每台手机独立记忆浏览状态**：当前所在页面、文件目录与已加载列表、媒体库缓存、勾选状态切走再切回即时恢复；缩略图缓存按设备序列号隔离，避免同名路径串图。
  - 正在投屏时一键切换设备，**自动把 scrcpy 投屏切到新手机**；当前设备离线时若有其他在线设备会自动切换过去。
- **应用管理**：第三方应用列表与版本号、启动、强行停止、导出 APK、卸载。
- **剪贴板**：无投屏画面的后台剪贴板通道，电脑与手机剪贴板双向互发，支持模拟粘贴到手机光标处。
- **实时投屏（自研 Rust 实现 scrcpy 5.2 客户端协议）**：
  - 启动官方 `scrcpy-server 5.2` 临时进程，H.264 硬编推流 + **OpenH264 纯 Rust 绑定解码**（含 NASM SIMD 加速）。
  - 鼠标点击 / 拖动 / 滚轮、键盘按键与文本输入、右键返回、系统按键（主页/返回/多任务/菜单/音量/电源/旋转/通知栏）。
  - 剪贴板自动同步、一键保存截图、画质/码率/帧率/音频 (raw PCM) / 唤醒 / 息屏保持唤醒等参数配置。
  - 投屏窗口直接关闭或退出软件时自动断开并清理手机端临时 jar 与进程，**退出零残留**。
- **连接体验**：自动识别 USB 与已配对无线 ADB 设备、记住无线地址、断线自动重连，也可手动输入 `IP:端口` 无线连接。

## 界面截图

| 主页与顶部设备切换栏 | 相册时间轴（日视图） |
| --- | --- |
| ![主页](screenshots/01-home.png) | ![时间轴](screenshots/02-photos.png) |

| 多设备同时在线、一键切换 | 原图大图预览 |
| --- | --- |
| ![多设备切换](screenshots/06-device-switcher.png) | ![原图预览](screenshots/03-photo-preview.png) |

| 时间轴（月视图） | 时间轴（年视图） |
| --- | --- |
| ![月视图](screenshots/03-timeline-month.png) | ![年视图](screenshots/04-timeline-year.png) |

| 文件管理 | 视频图标与预览（真实首帧解码） |
| --- | --- |
| ![文件](screenshots/04-files.png) | ![视频预览](screenshots/07-video-preview.png) |

| 实时投屏（多设备一键换机） | — |
| --- | --- |
| ![投屏](screenshots/05-mirror.png) | — |

## 下载使用（推荐）

直接从 [GitHub Releases](https://github.com/sfxp123/handshaker-rs/releases) 下载最新的 `HandShakerRust-win64.zip`：

1. 解压整个文件夹（内含 `HandShakerRust.exe` 与 3 个 MinGW 运行库 DLL，请勿单独抽离 exe）。
2. 双击 `HandShakerRust.exe` 运行。
   - 首次运行若出现 Windows SmartScreen 提示（程序未购买代码签名证书），点击 **「更多信息」→「仍要运行」**。
   - 程序内嵌了官方 `adb`（platform-tools）与 `scrcpy-server`，首次运行自动释放到 `%LOCALAPPDATA%\HandShakerRust\`，电脑无需另外安装 ADB 或 scrcpy。

### 连接手机

- **USB 连接**：手机开启「开发者选项」→「USB 调试」，连接电脑并在手机弹窗中允许调试。
- **无线 ADB 连接**：手机与电脑在同一局域网，开启「无线调试」（或在已插线状态执行 `adb tcpip 5555`），在软件引导页或顶部设备切换面板中输入 `手机IP:端口`（例如 `192.168.1.100:5555`）连接；多台无线手机可同时在线。

## 为什么这样组合（ADB + scrcpy）

scrcpy 协议本身只负责**音视频流、控制消息与剪贴板**，并不提供文件系统浏览能力。为了兑现「手机端零安装」的目标，本项目采用：

- **ADB（`exec-out` / `pull` / `push` / MediaStore 查询 / `pm`）**：负责文件、相册、音乐、视频、下载与应用管理，不依赖 AOA/MTP 协议弹窗，也不需要手机装任何 App。
- **scrcpy 5.2 协议**：负责实时投屏、触控/按键/文本注入与剪贴板同步。服务端 jar 临时放在 `/data/local/tmp` 由 `app_process` 启动，停止投屏时主动清理并验证无残留。

## 已知限制

- **锁屏安全策略（Android Keyguard）**：Android 10+ 在锁屏/安全窗口下会拦截 shell 来源的触控与按键注入。若锁屏界面点击无效，请先用手机指纹/人脸或侧边电源键配合解锁后再操控；进入桌面后的触控、滚轮与文字输入均已实测正常。黑屏/熄屏状态下投屏画面照常刷新。
- **HEIC 格式**：内置 `image` crate 未启用 HEIC 解码，列表显示占位卡片，可导出到电脑后用系统相册查看。
- **音视频内嵌播放**：音乐/视频在电脑端播放是导出到本地缓存后调用系统默认播放器；投屏音频支持实验性 raw PCM 输出（默认关闭，可在投屏面板开启）。

## 从源码构建

### 环境要求（Windows x64）

- Rust stable，目标工具链 `x86_64-pc-windows-gnu`：
  ```powershell
  rustup toolchain install stable-x86_64-pc-windows-gnu --profile minimal
  rustup default stable-x86_64-pc-windows-gnu
  ```
- MinGW-w64 UCRT 工具链（推荐 [winlibs](https://github.com/brechtsanders/winlibs_mingw) GCC 16.2 UCRT posix-seh 版，自带 `gcc/g++/ar/windres/nasm`），解压后将其 `mingw64\bin` 加入 `PATH`（或放到 `C:\tools\mingw64\bin`）。

### 一键构建 + 测试 + 打包

```powershell
powershell -ExecutionPolicy Bypass -File build-windows.ps1
```

脚本会自动：

1. 运行 `scripts/fetch-vendor.ps1`，从官方地址下载固定版本的 `platform-tools 37.0.4` 与 `scrcpy-server 5.2`，并做 **SHA-256 强校验**（这些二进制不会提交到 Git 仓库；直接 `cargo build` 时若缺失，`build.rs` 也会自动触发下载）。
2. 执行 `cargo test` 单元测试与 `cargo build --release` 编译。
3. 在 `dist/HandShakerRust-win64.zip` 生成便携包。

如果手动编译，也可直接：

```powershell
powershell -ExecutionPolicy Bypass -File scripts/fetch-vendor.ps1
cargo test --target x86_64-pc-windows-gnu
cargo build --release --target x86_64-pc-windows-gnu
```

### 真机自检（可选）

连接一台已开启 ADB 的设备后，可运行非交互集成自检（验证目录列举、中文文件上传/回读/字节比对、scrcpy 握手解码截图、退出无残留）：

```powershell
.\target\x86_64-pc-windows-gnu\release\handshaker-rs.exe --selftest
# 日志与自检解码截图输出在 %LOCALAPPDATA%\HandShakerRust\
```

## 项目结构

```
├── src/
│   ├── main.rs      # 入口、窗口配置、--selftest / --autostart-mirror、panic 日志
│   ├── app.rs       # 主窗口状态机、标题栏/侧栏/状态栏、弹窗、后台任务调度
│   ├── adb.rs       # ADB 封装、目录 stat 解析、MediaStore 查询、批量推拉、内嵌运行时释放
│   ├── mirror.rs    # scrcpy 5.2 握手/封包协议、控制消息编码、H.264 解码线程、会话清理
│   ├── audio.rs     # raw PCM 音频播放（cpal，重采样与抖动缓冲）
│   ├── thumbs.rs    # 图标库与缩略图缓存（多线程拉取 + 磁盘/纹理缓存）
│   ├── model.rs     # 数据模型与排序/路径工具
│   └── views/       # 主页、图片、媒体、文件、应用/剪贴板、投屏各视图
├── scripts/
│   ├── fetch-vendor.ps1     # 按固定版本与 SHA-256 拉取 platform-tools / scrcpy-server
│   ├── generate_icons.py    # 生成全部原创 PNG 图标与 app.ico（仅依赖 Pillow）
│   └── package-windows.ps1  # 组装便携 zip 与使用说明
└── .github/workflows/build-windows.yml  # CI：winlibs 固定版本构建、单测、打包与 Release 发布
```

如需重新生成图标：`python scripts/generate_icons.py`（需要 `pip install Pillow`）。

## 开源许可与致谢

- 本项目代码与原创图标以 [MIT License](LICENSE) 开源，第三方组件说明见 [NOTICE](NOTICE)。
- 投屏协议与临时服务端来自开源项目 [scrcpy](https://github.com/Genymobile/scrcpy)（Apache-2.0，Genymobile 及贡献者）。
- ADB 来自 [Google Android SDK Platform-Tools](https://developer.android.com/tools/releases/platform-tools)；H.264 解码来自 [Cisco OpenH264](https://github.com/cisco/openh264)。
