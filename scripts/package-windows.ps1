# Package HandShakerRust portable zip from an already-built release binary.
param(
    [string]$MingwBin = ""
)

$ErrorActionPreference = "Stop"
$root = Split-Path -Parent (Split-Path -Parent $MyInvocation.MyCommand.Path)
Set-Location $root

if (-not $MingwBin) {
    $candidates = @(
        $env:MINGW_BIN,
        "C:\tools\mingw64\bin",
        "C:\msys64\mingw64\bin",
        "C:\mingw64\bin"
    ) | Where-Object { $_ }
    foreach ($c in $candidates) {
        if (Test-Path (Join-Path $c "g++.exe")) { $MingwBin = $c; break }
    }
}
if (-not $MingwBin -or -not (Test-Path (Join-Path $MingwBin "g++.exe"))) {
    $gpp = Get-Command g++.exe -ErrorAction SilentlyContinue
    if ($gpp) { $MingwBin = Split-Path -Parent $gpp.Source }
}
if (-not $MingwBin) { throw "未找到 MinGW bin 目录（用于拷贝 libstdc++ 等 DLL）" }

$targetDir = Join-Path $root "target\x86_64-pc-windows-gnu\release"
$distRoot = Join-Path $root "dist"
$distDir = Join-Path $distRoot "HandShakerRust-win64"
if (Test-Path -LiteralPath $distDir) { Remove-Item -LiteralPath $distDir -Recurse -Force }
New-Item -ItemType Directory -Path $distDir -Force | Out-Null

Copy-Item -LiteralPath (Join-Path $targetDir "handshaker-rs.exe") -Destination (Join-Path $distDir "HandShakerRust.exe") -Force
foreach ($dll in @("libstdc++-6.dll", "libgcc_s_seh-1.dll", "libwinpthread-1.dll")) {
    $src = Join-Path $MingwBin $dll
    if (Test-Path -LiteralPath $src) {
        Copy-Item -LiteralPath $src -Destination $distDir -Force
    } else {
        throw "缺少运行库 DLL: $src"
    }
}

$guide = @"
HandShaker Rust（非官方第三方开源客户端）
================================================

特点：
1. 手机端零安装：不需要在手机安装任何 APK。
   - 文件、图片、音乐、视频、下载、应用、剪贴板管理通过 ADB 完成。
   - 实时投屏通过 scrcpy 5.2 协议完成，服务端临时运行在 /data/local/tmp，
     退出投屏时自动清理进程与临时 jar，不在手机留下应用或后台服务。

使用方法：
1. 解压整个文件夹（请保留同目录的 3 个 DLL），双击 HandShakerRust.exe。
2. USB 连接：
   - 手机开启「开发者选项」→「USB 调试」，插线并允许这台电脑调试。
3. 无线 ADB 连接：
   - 手机与电脑在同一局域网，手机开启「无线调试」（或在已插线状态执行 adb tcpip 5555）。
   - 在软件引导页输入手机 IP:端口（如 192.168.1.100:5555）连接。
4. 实时投屏：
   - 左侧点击「实时投屏」或首页「实时投屏」卡片 → 点击「启动投屏」。
   - 支持鼠标点击/拖动/滚轮、键盘输入、右键返回、剪贴板同步、保存截图。
   - 黑屏/熄屏操控：可在右侧面板关闭屏幕电源后保持投屏画面控制。
5. 相册时间轴（类似 OPPO 相册）：
   - 默认按拍摄日期分组浏览（今天 / 昨天 / 具体日期 + 星期），支持「日 / 月 / 年」三级缩放切换。
   - 月/年视图点击卡片可逐级下钻，右侧时间轴可拖动快速跳转年份日期。
   - 单击照片查看原图大图（方向键左右切换、Esc 关闭），点右上角圆圈多选，支持「选择本日」整组选择与导出。
6. Windows 式多选、Del 删除与窗口缩放：
   - 文件（列表/图标）、图片（时间轴/全部）、音乐、视频均支持鼠标拖动框选、Shift+点击区间多选、Ctrl+点击切换多选、Ctrl+A 全选、Esc 清空选择。
   - 选中文件后按 Del 键弹出删除确认框（Enter 确认删除、Esc 取消），直接从手机存储删除不进入回收站，请谨慎操作。
   - 窗口四边与四角可拖动调整大小；按 Ctrl+鼠标滚轮（或 Ctrl +/-、Ctrl+0）可整体缩放界面并在设置中微调。
7. 多设备同时连接与一键切换：
   - 支持多台 USB 与无线 ADB 手机同时在线连接、互不断开；点击顶部标题栏中间的设备胶囊即可打开设备切换面板一键换机。
   - 设备面板内可继续输入 IP:端口 添加另一台无线手机；每台手机独立记忆当前页面、文件目录、媒体列表与勾选状态，切回即时恢复。
   - 投屏状态下切换设备会自动将 scrcpy 投屏切换到新手机；缩略图缓存按设备隔离。
8. 文件复制 / 剪切 / 粘贴、视频图标与预览、框选修正：
   - 全部文件（列表/图标）支持复制、剪切、粘贴按钮与右键菜单，支持 Ctrl+C 复制、Ctrl+X 剪切、Ctrl+V 粘贴；可在手机内跨文件夹移动文件或文件夹，重名自动改名不覆盖，剪切项目会变暗提示。
   - 视频与音乐新增「列表 / 图标」视图切换；视频支持图标缩略图与「视频预览」弹窗（H.264 直接解码首帧画面，HEVC/H.265 等显示编码分辨率卡片并可一键用系统播放器播放，小文件自动缓存播放秒开）。
   - 修复框选时鼠标左键拖动与画布滚屏冲突导致反向滚动的问题；拖到列表上下边缘会自动沿拖动方向滚动。

注意事项：
- Windows SmartScreen：本程序未购买代码签名证书，首次运行若出现蓝色提示，
  点击「更多信息」→「仍要运行」即可。
- 锁屏状态：Android 系统安全策略（Keyguard）可能拦截投屏中的触控/按键注入；
  若点击无效，请先在手机或系统解锁后再操作。可在右侧面板用「电源键 / 点亮屏幕」配合。
- 音乐/视频播放：选中后导出到本地缓存并调用 Windows 默认播放器打开。
- HEIC 图片：列表显示占位图标，可导出到电脑后用系统相册查看。
- 本机运行库：内嵌官方 platform-tools (adb) 与 scrcpy-server，首次运行释放到
  %LOCALAPPDATA%\HandShakerRust\，无需电脑单独安装 adb 或 scrcpy。

开源与版权说明：
- 本项目为非官方第三方开源实现，与 Smartisan/锤子科技无关。
- 界面布局与交互逻辑参考经典 HandShaker，全部图标由 scripts/generate_icons.py 原创生成。
- 投屏协议与临时服务端来自开源项目 scrcpy（Apache-2.0，Genymobile 及贡献者）。
- ADB 来自 Google Android SDK Platform-Tools。
- 项目源码与问题反馈：请查看 GitHub 仓库 Releases / Issues。
"@

$guidePath = Join-Path $distDir "使用说明.txt"
$utf8Bom = New-Object System.Text.UTF8Encoding($true)
[System.IO.File]::WriteAllText($guidePath, $guide, $utf8Bom)

$zipPath = Join-Path $distRoot "HandShakerRust-win64.zip"
if (Test-Path -LiteralPath $zipPath) { Remove-Item -LiteralPath $zipPath -Force }
Compress-Archive -Path $distDir -DestinationPath $zipPath -CompressionLevel Optimal
Write-Host "打包完成: $zipPath"
