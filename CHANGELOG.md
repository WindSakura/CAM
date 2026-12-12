# 更新记录

## 4.1.1 · 2026-12-12

- **修复扫描与导入闪退（Critical）**：将 `start_scan` 与 `start_import` 中的 `tokio::task::spawn_blocking` 替换为 `tauri::async_runtime::spawn_blocking`，解决在同步 Tauri 命令（WebView2 FFI 回调线程）缺少 Tokio runtime 上下文时触发 `0xc0000409` 立即闪退的问题。
- **元数据解析防崩溃加固**：修复 EXIF 日期含多字节 UTF-8 字符时的切片边界风险，并对 TIFF/JPEG/PNG 偏移及 QuickTime 时间戳计算全面启用安全溢出检查。

## 4.1.0 · 2026-12-12

- **文件检索与扫描高效率化（Rust 引擎）**：
  - **两阶段并发扫描**：将素材扫描重构为「并发子目录发现 + 并发元数据提取」流水线，自适应调度多核工作线程，支持即时取消与 120ms 节流进度上报。
  - **消除冗余系统调用**：Windows 下直接复用 `FindNextFileW` 缓存元数据判断符号链接/目录联接与文件属性，免去每项两次 `symlink_metadata`；Unix 下先通过 `file_type()` 与扩展名过滤跳过非媒体文件。
  - **低 I/O 流式元数据解析**：取消每张照片固定读取 2 MB 的做法，改用线程复用 32 KB 缓冲区按容器结构精准读取——JPEG 按 marker 直达 APP1 Exif，TIFF/RAW（ARW/DNG/CR2/NEF/RW2/ORF/TIF）按偏移 `seek` 解析 IFD0/ExifIFD（支持超过 2 MB 处的尾部 IFD），PNG 跳过 `IDAT` 直达 `eXIf`，MP4/MOV/LRF 缓冲化读取 `moov/mvhd`。
  - **零分配分类与后处理优化**：重构扩展名分类、`PRIVATE/M4ROOT/THMBNL` 过滤状态机、15 分钟块本地日期缓存、惰性代理/附属文件时间回填与非稳定排序，并消除 `snapshot()` 双重全量克隆与 `build_plan` 整列表拷贝。
- **前端检索与筛选缓存优化（Compose WasmJs）**：
  - 预建小写路径搜索索引，修复 `selectedIds.toSet()` 每次重组导致缓存失效的问题，并记忆化已选统计、日期分组与批次字节汇总，大幅降低大素材量下输入搜索词和滚动列表的重组开销。
- **自动发布 GitHub Release**：
  - 升级 GitHub Actions 构建流水线，推送 `v*` 标签后自动打包 Windows x64、macOS arm64、macOS x64 安装包与 `SHA256SUMS.txt`，并从 `CHANGELOG.md` 自动提取对应版本更新日志发布 GitHub Release。

## 4.0.0 · 2026-12-07

- **主分支切换**：正式将 CAM 4.0.0 设为 `main` 主分支（早期 Flutter 2.2.0 归档至 `legacy/flutter-2.2.0` 分支）。
- **全新跨平台架构**：采用 **Tauri v2 + Compose Multiplatform (WasmJs) + Rust** 重构，原生支持 Windows x64 与 macOS（Apple Silicon / Intel）。
- **原生 COUI 2.1.0 界面**：全部控件迁移至原生 COUI 2.1.0 组件，修复深色模式文字对比度，内置 MiSans 字体与底部渐进模糊效果。
- **双平台 Rust 引擎**：
  - 统一实现素材扫描、EXIF / QuickTime 时间解析、日期批次分组、归档预览、复制与 SHA-256 校验。
  - 修复 macOS 下 `is_ignored_thumbnail_dir` 同时兼容 `/` 与 `\` 路径分隔符的问题。
  - 使用平台原生原子无覆盖发布（Windows `MoveFileExW` / macOS `renamex_np(RENAME_EXCL)`）保障目标文件安全。
- **CI/CD 自动构建**：新增 GitHub Actions 工作流，自动执行 `cargo test` 并产出 Windows x64、macOS arm64、macOS x64 安装包。

## 3.x（本地 Miuix 桌面版演进）

- `3.0.0 ~ 3.1.0`：基于 Kotlin / Compose Desktop / Miuix 与独立 Dart AOT 引擎实现工作台重构、MiSans 字体、底部渐进模糊、悬浮任务栏、搜索筛选与四步导入准备指示。

## 2.2.0

- 基于 Flutter / Dart 的 Windows x64 版本，支持网络位置、三种复制方式、SHA-256 校验与蓝灰暗色主题（归档于 `legacy/flutter-2.2.0` 分支）。
