# 更新记录

## 未发布

- **支持哈苏 RAW**：扫描与导入识别 `.3FR`（机身直出）和 `.FFF`（Phocus 导出），按照片 RAW 归类；能读取 FFF 写成 `2023-05-03T12:45:20` 的拍摄时间，不再退回文件修改时间。
- **相机名称自动识别哈苏机型**：如 X2D 100C 的 3FR 与 FFF 都识别为「Hasselblad X2D 100C」；`/Electronic Shutter` 这类快门后缀会去掉。
- **识别大疆 L1D-20c / L2D-20c**：Mavic 2 Pro 与 Mavic 3 照片的相机名称识别为「DJI 飞行器」，不再留空。

## 4.2.2 · 2026-12-13

- **修复冷启动状态角标乱码（`□□□`）**：绕开 COUI 2.1.0 `TagView` 内部构造 `TextStyle` 时漏传 `fontFamily` 的上游缺陷，`Badge` 改用 `SquircleShape(COUIRoundCorner.S)` + 绑定内嵌 `MiSans` 的 `COUITheme.textStyles.tag`，彻底消除 WasmJs 离线冷启动首帧出现三个方块的问题。
- **提升次级按钮禁用态可读性**：统一为 `Action(primary = false)` 设置 `disabledTextColor = scheme.labelSecondary.copy(alpha = 0.72f)`，解决深色模式下禁用态「扫描」「绑定当前设备名」「上移」文字偏暗的问题。

## 4.2.1 · 2026-12-13

- **修复 COUI 容器色同色隐身问题**：将误用的实心饱和色 `containerTheme` / `containerRed` / `containerGreen` 替换为基于 `COUITheme.colorScheme` 的柔和半透明语义容器底，修复底部栏禁用主按钮、状态徽章、步骤序号、侧边栏选中态与图标框出现蓝底蓝字/图标隐身的问题。
- **修复空状态插画显示与居中**：将 `EmptyState` 调整为 `EmptyStateSizeType.Medium` 并在批次列表面板内垂直居中，完整呈现空状态图标。
- **优化存储设备占位与边框统一**：未选择来源时「存储设备」下拉默认显示「选择已连接设备」占位项，不再误展示第一个系统盘；统一 `Choice` 与 `TransferDock` 边框为 `scheme.divider`，与输入框边框明暗一致。

## 4.2.0 · 2026-12-13

- **前端全面遵循 COUI 2.1.0 规范重构**：
  - 全站颜色 100% 切换至 `COUITheme.colorScheme` 语义 Token（零硬编码色值），所有圆角统一采用 COUI 连续曲率超椭圆 `SquircleShape(COUIRoundCorner.*)`，文字全面对齐 `COUITheme.textStyles` 排版阶梯并补全 MiSans `description`/`tag` 字体映射。
  - 手写控件全面替换为 COUI 原生组件：错误横幅改为 `TopTips`、状态标签改为 `TagView`、筛选胶囊改为原生计数 `Chip`、空状态改为 `EmptyState`、分组标题改为 `SmallTitle`，搜索与路径输入框启用原生一键清除按钮，紧凑按钮对齐 `ButtonDefaults` 小号规范。
  - 修复批次列表顶部滚动裁字、右侧类别选项字号层级倒挂与底部栏深色配色/禁用态对比度；新增 150ms 搜索防抖、扫描实时计数/进度显示、导入完成四步勾选态与预览警告折叠上限。
  - 升级 Compose Multiplatform 至 `1.13.0` 并关闭 Web 远程字体回退下载，拆出独立 `index.css`，配合严格 CSP 零外联报错；新增前端 `commonTest` 单元测试。
- **后端引擎可靠性、性能与安全性全面加固**：
  - **接通设备记忆**：扫描完成自动刷新本机存储设备列表并按非网络卷序列号自动匹配并填充绑定设备名（热插拔读卡器无需手动刷新）。
  - **消除重复 IPC 传输**：同步命令不再同时返回并重复广播全量 `EngineState`，将大素材库交互时的序列化与反序列化负载减半。
  - **导入复制与防覆盖优化**：同名文件预检先比对文件大小再算 SHA-256（避免大视频冲突白算双哈希），跨文件复用复制/校验缓冲区，导入后尽力保留源文件修改时间，并用 RAII 守卫确保暂存文件异常自动清理。
  - **健壮性与安全加固**：防 `Mutex` 中毒、后台任务及并发扫描 `catch_unwind` 兜底、重试后自动恢复完整预览；配置/历史/清单改用跨平台原子写入；规划时规范化符号链接与 `..` 路径防源目标重叠；启用严格最小 CSP 并移除 `walkdir`/`tokio` 无用依赖；清理未接线的 FastCopy 空壳设置项。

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
