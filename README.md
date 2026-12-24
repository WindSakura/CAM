# CAM

面向摄影师、摄像师和剪辑师的跨平台本地素材导入与归档工具。  
从存储卡、本地目录或网络共享扫描素材，实时预览归档路径，复制后逐文件进行 SHA-256 内容校验。

**当前主线版本：`4.2.2` · Windows & macOS · Tauri v2 + Compose WasmJs (COUI) + Rust**

[Releases](https://github.com/WindSakura/CAM/releases) ·
[Actions 构建产物](https://github.com/WindSakura/CAM/actions) ·
[更新记录](CHANGELOG.md)

---

## 架构概览

CAM 4.0.0 从早期单平台方案全面重构为跨平台架构：

| 层级 | 技术栈 | 说明 |
| --- | --- | --- |
| 桌面容器与原生引擎 | **Tauri v2 + Rust** | 内置扫描、元数据解析、复制、SHA-256 校验、磁盘空间检查与原子防覆盖写入，支持 Windows 与 macOS |
| 界面前端 | **Kotlin / Compose Multiplatform (WasmJs)** | 使用 **COUI 2.1.0**（`coui-ui` / `coui-preference`）与随包 **MiSans** 字体 |
| 自动构建与发布 | **GitHub Actions** | 一次构建 WasmJs 生产产物，供 Windows、macOS 打包和 Linux Rust 测试复用。推送 `v*` 标签自动发布 GitHub Release |

> 历史版本归档：早期的 Flutter 2.2.0 版本已保留在 [`legacy/flutter-2.2.0`](https://github.com/WindSakura/CAM/tree/legacy/flutter-2.2.0) 分支。

---

## 核心功能

- **高速多来源扫描**：支持存储卡、已连接磁盘、本地目录及网络共享路径；采用两阶段多线程并发扫描、零冗余系统调用目录遍历与低 I/O 流式 EXIF/RAW/QuickTime 元数据解析，并自动跳过 `PRIVATE/M4ROOT/THMBNL` 缩略图目录（兼容 Windows `\` 与 macOS `/` 路径分隔符）。
- **分类与批次管理**：自动区分照片 / RAW、视频、代理及附属文件（XML / SRT / LRF 等）；优先读取 EXIF / QuickTime 拍摄时间，按日期与可调拍摄间隔分组。
- **灵活归档与实时预览**：支持推荐层级归档或保留原卡目录结构、自定义目录层级与文件名模板、LRF 可选重命名、目标路径全量预览及目标磁盘可用空间检查。
- **可靠传输与校验**：
  - 来源文件始终只读保留，复制完成与内容校验成功严格分开呈现。
  - 采用平台原生原子无覆盖发布（Windows `SetFileInformationByHandle(FileRenameInfo)`、macOS `renameatx_np(RENAME_EXCL)`）。目标文件系统无法提供安全发布时，导入失败并清理暂存文件。
  - 支持 SHA-256 逐文件校验、重复文件内容确认、冲突保护、任务取消、失败重试、导入清单与传输日志导出。
- **现代交互体验**：
  - COUI 2.1.0 控件、随包 MiSans 字体（Regular / Medium / Semibold）。
  - 浅色、深色和跟随系统主题，Windows 自动同步 DWM 标题栏深浅色。页面底部使用渐变遮罩和悬浮任务栏。
  - 文件名/路径搜索、“全部 / 已选 / 未选”计数筛选与四步导入准备状态提示。

---

## 下载与安装

1. 前往 [Releases](https://github.com/WindSakura/CAM/releases) 或最新的 [GitHub Actions](https://github.com/WindSakura/CAM/actions) 工作流下载对应平台产物：
   - **Windows x64**：`CAM-windows-x64`（`.exe` / `.msi`）
   - **macOS Apple Silicon**：`CAM-macos-arm64`（`.dmg` / `.app`）
   - **macOS Intel**：`CAM-macos-x64`（`.dmg` / `.app`）
2. 程序目前未进行商业代码签名，首次启动时如遇系统安全提示，请按系统指引放行。

---

## 本地开发与构建

### 环境要求

- **JDK 21**（用于编译 Kotlin / Compose WasmJs 前端）
- **Rust 工具链**（`stable`）与 **Node.js 22 + pnpm 10**（用于 Tauri v2 打包）
- Windows 需安装 Visual Studio Build Tools（MSVC）；macOS 需安装 Xcode Command Line Tools

### 常用命令

**本地桌面构建（含 WasmJs 生产前端）**

```bash
pnpm install
pnpm run build
```

仅构建前端时运行 `pnpm run build:ui`。

**Windows 一键脚本（PowerShell）：**

```powershell
# 开发构建
.\scripts\build-win.ps1

# 发布构建
.\scripts\build-win.ps1 -Release
```

**macOS 一键脚本（Bash）：**

```bash
# 开发构建
./scripts/build-mac.sh dev

# 发布构建（生成 .dmg / .app）
./scripts/build-mac.sh release
```

**运行 Rust 引擎单元测试：**

```bash
cd src-tauri
cargo test
```

### 配置与数据目录

默认存储在系统本地应用数据目录下的 `CAM-COUI` 文件夹中，可通过环境变量 `CAM_COUI_DATA`（或兼容变量 `CAM_MIUIX_DATA`）指定自定义目录，便于测试隔离。

---

## 目录结构

```text
.
├── .github/workflows/build.yml   # Windows / macOS 打包与 Linux Rust 测试
├── src/
│   ├── commonMain/               # Compose Multiplatform (COUI) 界面与状态管理
│   └── wasmJsMain/               # WasmJs 入口与 Tauri JS Bridge
├── src-tauri/
│   ├── src/engine/               # Rust 双平台核心引擎（扫描、复制、校验、平台适配）
│   └── tauri.conf.json           # Tauri v2 应用与打包配置
├── scripts/                      # Windows / macOS 本地构建脚本
├── build.gradle.kts              # Kotlin/WasmJs & COUI 依赖配置
└── package.json                  # Tauri CLI 脚本配置
```
