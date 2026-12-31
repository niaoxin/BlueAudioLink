# BlueAudioLink

用 **Rust + 原生 Win32 / WinRT / WASAPI / Direct2D** 开发的超轻量 Windows 10/11 蓝牙音频接收器（A2DP Sink），专为解决微软商店版 `Bluetooth Audio Receiver` **经常连不上、连上没声音、后台易断流** 等痛点而设计。

## 核心亮点

- **极致轻量，内存极低**
  - 单文件可执行程序仅 **~400 KB**（内嵌多分辨率高清矢量图标），零外部运行时依赖。
  - 最小化到系统托盘后自动释放 Direct2D 画布并压缩工作集，常驻工作集 **< 1 MB**（私有提交 ~4 MB），空闲 CPU 占用 **0%**。
- **专治“连不上”与“连上没声音”**
  - **原生 Win32 进程**：非 UWP 应用，最小化/锁屏不会被系统挂起断流。
  - **规范握手 + 智能退避重试**：每次连接先清理旧句柄，按 `StartAsync → 缓冲等待 → OpenAsync` 握手并带超时取消；失败自动退避重试，意外断线或手机重新靠近时后台自动重连。
  - **切耳机自动热修复**：通过 Core Audio `IMMNotificationClient` 监听默认播放设备切换，防抖后自动重建 A2DP 通道，避免切换耳机/音箱后假连接无声。
  - **自动解除静音守护 & 一键声音急救**：自动检查并解除系统主输出或蓝牙音频会话静音，内置实时电平条（VU Meter）与一键管理员重启 `BTAGService` 急救。
  - **内置蓝牙冲突体检**：自动检测 `bthserv` / `BTAGService` 状态、免提通话通道（Hands-Free）抢占及单蓝牙网卡同时收发冲突。
- **Windows 11 原生毛玻璃 UI & 多套配色**
  - 支持 **Acrylic（毛玻璃）** 与 **Mica（云母）** 材质一键切换。
  - 内置 5 套配色主题：**极光深海 / 樱花霓虹 / 森境翡翠 / 落日琥珀 / 晴空霜白**。
  - 4×4 超采样抗锯齿矢量状态图标，托盘图标随连接状态平滑变色（蓝紫待机 / 翡翠已连 / 琥珀重连 / 珊瑚红异常）。
- **绿色便携，自由移动**
  - 支持自由移动到任意盘符或 U 盘（同目录新建空文件 `portable.flag` 即可让配置随身携带）。
  - 托盘右键或附带脚本一键添加到 **开始菜单 / 桌面 / 开机自启**；移动程序位置后再次运行会自动同步更新已有快捷方式和自启路径。

## 下载使用

前往本仓库右侧 **[Releases](https://github.com/niaoxin/BlueAudioLink/releases)** 页面下载：
- `BlueAudioLink-v1.0.0-Portable.zip`（推荐：含主程序、一键添加/清理开始菜单脚本和使用说明）
- 或单独下载 `BlueAudioLink.exe`（单文件绿色直运行）

## 从源码编译

环境要求：Windows 10 (2004+) / Windows 11、Rust (`x86_64-pc-windows-msvc`)、Visual Studio C++ Build Tools + Windows 10/11 SDK。

在 Visual Studio Developer Command Prompt（或执行 `vcvars64.bat`）中运行：

```powershell
cargo build --release
```

生成的可执行文件位于 `target/release/BlueAudioLink.exe`。

## License

MIT
