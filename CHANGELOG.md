# 更新记录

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
