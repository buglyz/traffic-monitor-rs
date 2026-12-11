# TrafficMonitor-RS

使用 Rust 完整重写的轻量级 Windows 桌面网速与硬件资源监控工具，对标 [zhongyang219/TrafficMonitor](https://github.com/zhongyang219/TrafficMonitor) Lite 版核心能力，静态链接 CRT，零外部运行时依赖（无需安装 MSVC Redistributable）。

## 核心特性

- **实时网速监控**：基于 Windows `GetIfTable2` / IP Helper API，支持自动选择活跃网卡、手动切换指定网卡、全部网卡流量汇总，支持 `B/s` 与 `b/s` 单位切换及自动进制换算。
- **系统与硬件监控**：
  - CPU 总利用率（`GetSystemTimes`）与主频（PDH 性能计数器）
  - 内存利用率及已用/总容量（`GlobalMemoryStatusEx`）
  - GPU 3D 引擎利用率与硬盘活动时间（PDH 性能计数器，无需管理员权限）
- **桌面悬浮主窗口**：双缓冲 GDI 自绘、置顶、鼠标穿透、锁定位置、透明度调节、展开显示更多硬件信息、自定义皮肤切换。
- **任务栏嵌入窗口**：自动适配 Windows 10 与 Windows 11 任务栏布局，支持浅色/深色系统主题自动适配、多指标横向/双行紧凑排布与独立配色。
- **历史流量统计**：按日自动记录并持久化上传/下载流量，支持日/月/年汇总列表查看。
- **网络详细信息与选项设置**：查看当前网卡 IPv4/MAC/连接速率/状态/累计流量，可视化配置常规、主窗口与任务栏参数，支持开机自启动。
- **全云端构建**：通过 GitHub Actions (`windows-latest`) 自动完成格式化检查、Clippy、单元测试与 Release 产物打包。

## 使用说明

1. 从 [GitHub Actions](https://github.com/buglyz/traffic-monitor-rs/actions) 或 Releases 下载 `traffic-monitor-rs-windows-x86_64.zip`。
2. 解压后直接运行 `traffic-monitor.exe`。
3. 右键点击悬浮窗、任务栏监控区或系统托盘图标，即可切换网卡、更换皮肤、查看网络详情/历史流量或打开选项设置。

## 皮肤目录

皮肤文件位于程序同级 `skins/` 目录，每个皮肤一个子目录，支持 `skin.toml`（也可兼容基础 `skin.xml`），可配置背景色、边框色、各指标字体颜色以及可选背景图（PNG/BMP/JPG）。
