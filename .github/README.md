<div align="center">

<img src="../resources/logo.svg" width="112" height="112" alt="Argus 标志">

# Argus for Mac

**任务管理器 [Argus](https://github.com/Ray-lea/Argus) 的 macOS 移植版**

[![平台](https://img.shields.io/badge/%E5%B9%B3%E5%8F%B0-macOS%2013%2B%20(Apple%20%E8%8A%AF%E7%89%87)-1f2937)](#系统要求)
[![Mac 正式版](https://img.shields.io/badge/macOS-v0.10.0-2f80ed)](https://github.com/omsd512-W/Argus-macos/releases/latest)
[![许可证](https://img.shields.io/badge/%E8%AE%B8%E5%8F%AF%E8%AF%81-AGPL--3.0--or--later-A42E2B?logo=gnu&logoColor=white)](../LICENSE)

[功能](#功能) · [下载与安装](#下载与安装) · [从源码构建](#从源码构建) · [与 Windows 版的差别](#与-windows-版的差别) · [与上游的关系](#与上游的关系) · [English](#english)

</div>

<br>

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="../docs/images/macos/processes-dark.png">
  <img src="../docs/images/macos/processes-light.png" alt="进程页按应用列出 CPU、内存、磁盘、GPU、网络与功耗。Safari 展开后，列出为它工作的网页、GPU 与网络进程。">
</picture>

<br>

Argus 采用 Rust 编写，界面基于 GPUI Kit。Mac 版沿用原版的界面、历史记录与规则，采集部分改用 macOS 自身的接口，控件按 macOS 的样式绘制。

> [!NOTE]
> 本仓库由社区独立维护。[下载 Mac 正式版](https://github.com/omsd512-W/Argus-macos/releases/latest)（Apple 芯片）。

## 功能

- **进程** 按应用、进程树或列表查看全部账户的进程，也可用**分布**视图比较 CPU 和内存占用。支持按类型分组、按用户名排序，查看磁盘读写合计并切换资源值的显示单位。
- **进程标识** 离线校验程序文件的数字签名。可在进程名称旁标出未签名、签名无效、通过 Rosetta 转译运行或以 root 身份运行的非系统进程。临时签名单独显示在**数字签名**列和详细信息中。
- **关注和搜索** 点按星标只看关注的进程。进程、服务、启动和连接页可以按字段组合搜索。例如，`user:root name:launchd | name:Finder` 匹配由 root 运行的 launchd 或任意 Finder 进程。命令行搜索限当前账户。
- **功耗**：每个进程的功率以瓦显示，处理器部分由系统按进程计量。
- **性能** 查看每个 CPU 核心的利用率与频率，以及温度、功耗、磁盘、网络与神经网络引擎。切换到内存或 GPU 详情，查看内存压力、压缩与交换空间、渲染与分块负载等曲线。
- **硬盘健康**：NVMe 硬盘的温度、剩余寿命、读写总量与全部 SMART 属性。
- **电池**：电量、充放电功率、剩余时间、健康度与循环次数。
- **连接** 按端口、地址或进程查找 TCP 与 UDP 连接。进程页的**本机回环**列单独统计系统归到回环接口的流量。
- **文件占用**：将文件或文件夹拖到窗口上，查找正在使用它的进程。
- **进程检查**：列出一个进程打开的文件与连接、映射到内存的文件，以及全部线程。
- **历史记录** 用触控板双指捏合缩放曲线，左右滑动查看其他时段。在历史进程表中用 ↑ 和 ↓ 选行，按回车键展开分组或定位进程。也可持续观察指定的程序。
- **规则与效率模式** 在独立窗口中筛选、编辑规则或撤销删除。可在程序启动时自动降低优先级或切换效率模式。
- **服务与启动项** 查看 launchd 任务的登录、开机和定时触发条件，更改当前账户的任务，管理登录时启动的项目。
- **桌面监控** 在独立窗口中预览列表、曲线、仪表、横条、磁贴或矩阵。可调整缩放、背景不透明度和磁盘顺序，设置读数名称与阈值颜色。
- **菜单栏与快捷键** 可选择显示 CPU、内存、GPU、磁盘活动时间、网络上下行速度或受支持的神经网络引擎占用率；也可选择“奔跑小猫”，或“小猫 + 文字”同时显示两者。小猫的奔跑速度随 CPU 利用率变化，并按所选读数在阈值中的偏高、严重级别变为琥珀色或红色。网络速度可只显示下载或上传，也可两者同时显示；双向显示时下载在上、上传在下。右键点按可暂停刷新、运行新任务或退出。在任意程序中按 <kbd>⌃</kbd>+<kbd>⌥</kbd>+<kbd>Esc</kbd> 显示或隐藏窗口，组合键可更改。
- **AI 访问** 本机的 AI 客户端可通过 MCP 只读查询进程、性能、历史记录、服务与启动项，也可查询单个进程的历史曲线。此功能默认关闭。

Argus 以当前用户的权限运行，不安装以 root 运行的组件，不含使用遥测。当前源码内置 15 种语言，支持在**设置 → 语言与外观**中试用本地语言插件。

<table>
<tr>
<td width="50%"><picture><source media="(prefers-color-scheme: dark)" srcset="../docs/images/macos/performance-dark.png"><img src="../docs/images/macos/performance-light.png" alt="性能页显示 CPU 最近一分钟的利用率曲线，以及各类核心的频率、温度与功耗"></picture></td>
<td width="50%"><picture><source media="(prefers-color-scheme: dark)" srcset="../docs/images/macos/disk-dark.png"><img src="../docs/images/macos/disk-light.png" alt="磁盘详情页显示健康状况、温度、剩余寿命、读写总量与 SMART 属性"></picture></td>
</tr>
<tr>
<td width="50%"><picture><source media="(prefers-color-scheme: dark)" srcset="../docs/images/macos/connections-dark.png"><img src="../docs/images/macos/connections-light.png" alt="连接页列出各进程的协议、本地与远程地址、端口和状态"></picture></td>
<td width="50%" valign="top"><br>图中的进程、数值与地址均为示例数据。</td>
</tr>
</table>

## 系统要求

- macOS 13 或更高版本
- Apple 芯片

## 下载与安装

1. 从[正式版发布页](https://github.com/omsd512-W/Argus-macos/releases/latest)下载 DMG 或 ZIP。两者包含同一份应用。
2. 打开 DMG，将 Argus 拖到“应用程序”文件夹，复制完成后推出磁盘映像。使用 ZIP 时，先解压，再将 `Argus.app` 移到“应用程序”文件夹。
3. 从“应用程序”打开 Argus。应用采用临时签名，未经 Apple 公证。若 macOS 提示无法验证开发者，请确认下载来源后，打开**系统设置 → 隐私与安全性**，点按**仍要打开**。

Argus 每天检查一次正式版，在后台下载并校验签名，确认后才会安装。预发布版之间不自动更新，正式版发布后会更新到正式版。检查更新可在**设置 → 更新**中关闭。

**历史记录兼容性** Mac 版默认沿用原有精度和文件格式。开启**设置 → 数据与历史 → 压缩新建的历史记录**后，新建的每日记录与进程观察会节省空间，部分读数会舍入。已有文件继续使用原格式。旧版无法读取压缩文件，降级前请备份历史记录文件夹。

## 从源码构建

构建前需准备以下环境：

- Xcode 命令行工具，可用 `xcode-select --install` 安装，不需要完整的 Xcode
- [Rust](https://rustup.rs/) 1.100.0 或更高版本
- Node.js 24.22.3 及以上的 24.x 版本，或 26.13.1 及以上的 26.x 版本

```sh
git clone https://github.com/omsd512-W/Argus-macos.git
cd Argus-macos
node scripts/bundle-macos.mjs
open target/release/bundle/Argus.app
```

首次构建需下载依赖，耗时几分钟。完成后，可将 `target/release/bundle/Argus.app` 移到“应用程序”文件夹。

构建结果为临时签名，经网络传给其他电脑后，首次打开同样会被 macOS 拦截。拥有开发者证书时，可用 `--identity` 指定签名身份。

## 与 Windows 版的差别

| 项目 | Mac 版的情况 |
| --- | --- |
| 其他账户的进程 | 有 CPU、内存与网络读数；磁盘读写与功耗显示为未知，系统只向当前用户提供 |
| 外接硬盘 | 可显示系统报告的 USB 协商速率或雷雳与 USB4 隧道信息。健康读数依赖 macOS 的 NVMe SMART 接口，USB 硬盘盒通常不提供 |
| 系统服务 | 可以查看；更改需要 root 权限，Argus 会提示拒绝访问 |
| 进程优先级 | 只能降低，提高需要 root 权限；降低后须重新启动程序才能恢复 |
| 文件占用、进程检查 | 只能读取当前账户的进程，系统不向其他程序提供其余账户打开的文件 |
| 创建内存转储 | 不提供，系统限制读取其他程序的内存 |
| 断开连接、I/O 优先级、拾取窗口定位进程 | 系统没有对等的接口 |
| 任务栏监控、托盘图标样式 | macOS 使用菜单栏，可选择文字指标、按阈值着色的奔跑小猫，或将两者并排显示 |
| 神经网络引擎 | 支持的机型可查看整机 NPU 利用率。系统不提供单个进程的读数 |
| 应用内更新 | 只更新到正式版，没有测试版通道，也不发送系统通知 |

采集方式、统计口径与限制的依据见[架构文档的“macOS 移植”](../docs/architecture/macos.md)。

## 快捷键

| 操作 | 按键 |
| --- | --- |
| 显示或隐藏 Argus | <kbd>⌃</kbd>+<kbd>⌥</kbd>+<kbd>Esc</kbd>（在其他程序中也可用，可更改） |
| 切换页面 | <kbd>⌘</kbd>+<kbd>1</kbd> … <kbd>⌘</kbd>+<kbd>9</kbd> |
| 下一个 / 上一个页面 | <kbd>Ctrl</kbd>+<kbd>Tab</kbd> / <kbd>Ctrl</kbd>+<kbd>Shift</kbd>+<kbd>Tab</kbd> |
| 搜索 | <kbd>⌘</kbd>+<kbd>F</kbd> |
| 按名称定位服务 | 服务列表获得焦点后按字母或数字，中文名称按拼音首字母匹配 |
| 运行新任务 | <kbd>⌘</kbd>+<kbd>N</kbd> |
| 临时暂停刷新 | 按住 <kbd>⌘</kbd>，松开后恢复（进程页、性能页） |
| 结束进程 | <kbd>⌥</kbd>+<kbd>E</kbd> 或 <kbd>⌘</kbd>+<kbd>⌫</kbd> |

完整按键列表见**设置 → 快捷键 → 查看快捷键**。

## 与上游的关系

本仓库从 [Ray-lea/Argus 的 `acddf326`](https://github.com/Ray-lea/Argus/commit/acddf326) 分叉。当前源码跟进[上游 v0.10.0](https://github.com/Ray-lea/Argus/releases/tag/v0.10.0)，独立维护采集、AppKit 窗口、历史计量与更新渠道。已发布版本的功能以各版发布说明为准。

- Windows 版请前往[上游仓库](https://github.com/Ray-lea/Argus)或[官网](https://argustask.com/)下载，其介绍见[上游的 README](../README.md)。
- Mac 版的问题请提交到[本仓库的 Issues](https://github.com/omsd512-W/Argus-macos/issues/new?template=01-macos.yml)，不要提交到上游仓库。
- 仓库中的使用指南与官网文档以 Windows 版为准，Mac 版的差别以本页和架构文档为准。

## 致谢

- [Ray-lea](https://github.com/Ray-lea) 与 [Argus 的全部贡献者](https://github.com/Ray-lea/Argus/graphs/contributors)
- [EveSunMaple](https://github.com/EveSunMaple)：macOS 界面与窗口的首批移植（[上游 #356](https://github.com/Ray-lea/Argus/pull/356)）
- [entrptaher](https://github.com/entrptaher)：处理器与 GPU 的温度、功耗读取，每个进程的 GPU 占用，以及全局快捷键与 AI 访问的接入思路
- [macmon](https://github.com/vladkens/macmon)：Apple 芯片的传感器与功耗读取方法
- [Stats](https://github.com/exelban/stats)：部分系统接口的选取

各第三方组件的许可声明见 [THIRD-PARTY-NOTICES-macOS.txt](../THIRD-PARTY-NOTICES-macOS.txt)。

## 许可证

依据 [GNU Affero General Public License](../LICENSE) 第 3 版或任何更高版本（`AGPL-3.0-or-later`）发布，与上游相同。

## English

Argus for Mac is a community port of [Argus](https://github.com/Ray-lea/Argus) for Apple silicon running macOS 13 or later. Star processes, inspect unified memory and GPU charts, or add fan speeds to the desktop monitor. The app also tracks CPU, disk, network, power, battery and process history. It runs without root and has no telemetry. Optional read-only MCP access is off by default.

The current source tracks upstream v0.10.0. It adds field search, per-process history queries, separate editors for rules and desktop monitors, a choice of menu bar metrics, resumable update downloads and language plugins. It includes 15 languages. See each release's notes for the features in that build.

[Download the latest stable release](https://github.com/omsd512-W/Argus-macos/releases/latest). Open the DMG or unzip the archive, then drag Argus into Applications. Both downloads contain the same app. The app is signed ad hoc and has not been notarized by Apple. If macOS blocks the first launch, verify the download source and choose **Open Anyway** under **System Settings → Privacy & Security**. In-app updates only offer stable releases.

History compression is optional. It saves space by rounding some readings in newly created daily files and process observations. Existing files keep their format. Older versions cannot read compressed files. Back up the history folder before downgrading.

To build it yourself, install the Xcode command line tools, Rust 1.100 and Node.js 24 or 26, run `node scripts/bundle-macos.mjs` and open `target/release/bundle/Argus.app`. Report Mac-specific problems [in this repository](https://github.com/omsd512-W/Argus-macos/issues/new?template=01-macos.yml).
