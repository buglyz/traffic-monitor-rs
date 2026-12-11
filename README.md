# TrafficMonitor-RS

使用 Rust 完整重写的 Windows 桌面网速与硬件监控工具，全面对标 [zhongyang219/TrafficMonitor](https://github.com/zhongyang219/TrafficMonitor) 并实现 **原版 C++ DLL 插件（PluginInterface API v1~v8）二进制 ABI 兼容**。静态链接 CRT，零外部运行时依赖。

## 核心特性

- **原版 C++ DLL 插件二进制兼容 (`plugins/*.dll`)**：
  - 精确实现 MSVC x64 C++ 虚表布局（`ITMPlugin`、`IPluginItem`、`ITrafficMonitor`、`IPluginDrawer`，完整支持 API v1~v8）。
  - 支持原版文本型与自绘型插件（`DrawItem` / `DrawItemEx`）、任务栏资源占用图、双行独占项、鼠标点击/滚轮交互、托盘悬浮提示、插件命令右键菜单以及原生插件选项对话框（`ShowOptionsDialog`）。
  - 内置「插件管理」窗口，可查看状态、打开插件自带设置并按插件文件启用/禁用。
- **全部 13 项内置监控指标**：
  - 上传速度、下载速度、总网速、今日流量（`GetIfTable2` + IPv4 映射，支持自动选卡/手动选卡/全部连接汇总，`B/s` & `b/s` & 固定 KB/MB 单位切换）。
  - CPU 利用率与主频、内存利用率/已用/可用容量、GPU 利用率（PDH + NVML）、硬盘活动率（PDH）。
  - 硬件温度监控（CPU / 显卡 / 硬盘 / 主板温度，后台非阻塞融合 NVML、LibreHardwareMonitor/OpenHardwareMonitor WMI 与 Windows ACPI 热区，支持 `℃`/`℉`）。
- **桌面悬浮主窗口 & 原版皮肤兼容**：
  - 完整解析原版 `skin.xml`（多色项、`layout_s`/`layout_l` 坐标对齐、`<plugin_map>`、`background[_l].png/bmp`）以及 `skin.toml`。
  - 支持置顶、鼠标穿透、锁定位置、透明度、全屏自动隐藏、边缘自动吸附、可配置双击动作与更换皮肤对话框。
- **Win10 / Win11 任务栏嵌入窗口**：
  - 自动适配系统深浅色主题、资源占用进度条、Explorer 重启自动重挂、多指标与插件同屏展示。
- **历史流量统计与超限提醒**：
  - 按日持久化流量记录，支持日/周/月/季/年 5 种统计视图与一键导出 CSV；支持内存/CPU 温度/今日流量超限气泡提醒。
- **全云端构建**：
  - 通过 GitHub Actions (`windows-latest`) 自动完成 Clippy、单元测试、格式检查与静态链接单文件 `.exe` 打包。

## 使用说明

1. 从 [GitHub Actions](https://github.com/buglyz/traffic-monitor-rs/actions) 或 Releases 下载 `traffic-monitor-rs-windows-x86_64.zip`。
2. 解压后运行 `traffic-monitor.exe`。
3. 将 64 位（x64）原版 TrafficMonitor 插件 `.dll` 放入同级 `plugins/` 目录，将原版皮肤放入 `skins/` 目录即可直接使用。
