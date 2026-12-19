# Windows 冷编译计时 — 链接器对照 (95ec4065)

本机、本任务 VM (`intcad-win-client-204-win-timing-6f41ba436742-wintime`) 实测；未推送、未改仓库。
对象：`develop 95ec4065cdbfca23d41259d4b9c2a8ed9ffadd82`，Rust 1.99.1 固定，目标
`x86_64-pc-windows-msvc`，`-C target-feature=+crt-static`，`--release --locked --timings`，
8 vCPU / 16 GiB，每个变体独立空 target/home/temp，共享已填充的 `W:\t\cargo`、`W:\t\rustup`（无下载）。
Windows Defender 实时/行为防护全程默认开启，**无排除**（A/L/D4 前后快照均为 `ExclusionPath=null`）。

驱动：`scripts/timing_lld.py`（独立新驱动，未改旧驱动；旧 `exclusions.ps1` 未运行）+ `scripts/runmeasure.{ps1,sh}`。
证据校验：`scripts/inspect_bins.py` 与仓库自带 `desktop/packaging/windows/check-static-crt.ps1`。

## 实测结果

| 变体 | 变更 | exit | cargo wall | 主机 1m load 均值/最大 | 单元 span | 单元时长和 | 平均并行 |
|---|---|---:|---:|---:|---:|---:|---:|
| A（已有基线） | 默认 link.exe，默认并行 | 0 | **2502.0 s** | 38.93 / 57.19 | 2500.6 s | 15054 s | 6.02 |
| L（新，rust-lld） | 仅链接器 = 工具链自带 `rust-lld.exe` | 0 | **3011.5 s** | 43.80 / 63.28 | 3005.3 s | 17674 s | 5.88 |
| D4（新，对照） | 默认 link.exe，`-j4` | 0 | **3490.0 s** | 37.80 / 75.90 | 3489.3 s | 12112 s | 3.47 |

宿主机 16 核，loadavg 约 38–44（约 2.5× 超订），采样来自 `/proc/loadavg`（每约 30 s）。
`rust-lld` env：`CARGO_TARGET_X86_64_PC_WINDOWS_MSVC_LINKER` = 工具链
`lib/rustlib/x86_64-pc-windows-msvc/bin/rust-lld.exe`，sha256 `53d7ea9474ddbb0f0eda351f2dace3259e77f1175537f64d321c232bc8d29b68`。

### 产物与校验（均实测）

| 变体 | intcad.exe 字节 / sha256 前 16 | intcad-cli.exe 字节 / sha256 前 16 | 静态 CRT | 构建记录 | `--version` 启动 |
|---|---|---:|---|---|---|
| A | 247,372,288 / `51dc5d5c05bbc919` | 153,704,960 / `8e482099b7632a0c` | 通过 | commit 95ec4065 ✓ | `intcad 0.1.4` / `intcad-cli 0.1.4` |
| L | 246,556,160 / `a8256adc2dae089c` | 153,165,312 / `1036676c50c403ee` | 通过 | commit 95ec4065 ✓ | `intcad 0.1.4` / `intcad-cli 0.1.4` |
| D4 | 247,372,288 / `2fe1a2be5b078b0b` | 153,704,960 / `9d6b1e68f80f7ab5` | 通过 | commit 95ec4065 ✓ | `intcad 0.1.4` / `intcad-cli 0.1.4` |

- 静态 CRT：`vcRuntimeImports=[]`（无 vcruntime140/msvcp140）；仓库 PS1 对 L、D4 两个可执行文件均输出 `ok … static C runtime`。
- 构建记录：`intcad.exe` 内嵌 `INTCAD_BUILD_INFO_V1`（release=1, version=0.1.4, commit=95ec4065…, date=2026-12-15）；`intcad-cli.exe` 无该记录（A/L/D4 一致）。
- rust-lld 产物比默认 link.exe 小：intcad −816,128 B（−0.33%），cli −539,648 B（−0.35%）。A 与 D4 大小相同但 sha 不同（构建非字节可复现）。

## 分析：实测 vs 推断

- **实测**：L 比 A 慢 +509.5 s（+20.4%）；D4 因 `-j4` 慢 +988 s（+39.5%）。
- **实测**：L 的 `cargo --timings` 显示所有编译单元整体变慢（并行度基本不变 6.02→5.88）。例如
  `solidcore` codegen 1484 s→1987 s（+34%），`cadmpeg-ir` codegen 1252 s→1665 s（+33%），
  单元时长总和 +17%。
- **推断**：+509.5 s **不能归因于 rust-lld**。链接器只在最后链接两个二进制时运行，不可能让
  各 crate 的 codegen 统一变慢 ~33%；这来自宿主机争用（load 均值 38.9→43.8，16 核上已超订）。
  因此本次 A vs L 不是干净的链接器速度对照；结论只能说明 **rust-lld 功能正确**（可链接、
  静态 CRT 保持、产物略小），无法判定链接器本身的快慢。
- **推断**：D4（`-j4`）把平均并行度降到 3.47、wall 增至 3490 s，说明该 VM 上 wall 由并行度与
  主机负载主导，不是链接器。

## 无效/未测

- **B 无效不使用**：中断前遗留的 B（带 Defender 排除启动、中途排除被移除）已原样归档在
  `B-invalid/`，未用于比较。
- 未做：同条件交错的 A/L 重复测量（需要空闲主机或重跑 A 对照，受本次“不重跑 A”与宿主高负载限制）。
- 大二进制（约 800 MB）未导出到宿主；仍保存在本任务 VM 磁盘 `W:\t\out\{A,L,D4}`，已导出
  尺寸/sha256/导入/构建记录于 `inspect_all.json`。

## 文件

`A/`（既有）、`L/`、`D4/` 各含 `build.log`、`result.json`、`defender.jsonl`、`hostload.txt`、
`cargo-timings/`；`B-invalid/` 为无效 B 归档；`inspect_all.json` 为三变体产物校验；
`scripts/` 为本次驱动与检查脚本原件。二进制与 VM 磁盘未清理。
