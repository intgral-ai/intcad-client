# 发布包带内置助手（八种格式）实施计划

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** 受保护的发布流水线（`intgral-ai/intcad-client` 的 `main`）从包含 Work Items 的 `develop` 提交产出八种安装包（Linux x86_64 deb、rpm、Arch、Flatpak、AppImage、tar.gz；Windows x64 MSI；macOS ARM64 DMG），每个都带内置助手 `mastra-agent/`；除 macOS 外完成安装验收，安装后助手能接手 Tickets 的“交给助手”。

**Architecture:** 源码侧（`develop`）合入候选、Platform 对齐到 `e8c576e`、恢复内置助手的构建入口。发布控制面（`main`）现有八条通道全部关着，且每条都要一个绑定**本次 run** 的批准产物（工具 + 文件清单）和附加产物（非二进制文件，含助手）。因此新增一个“打包输入” workflow：在受保护 run 停在环境审批时被发起，读取该 run 的 binding 与二进制摘要，构建三平台助手，生成八种格式的批准产物与附加产物；再由钉值助手脚本算出八份运行钉值，负责人写入环境密钥并批准。验收证据整理成 `intcad-product-acceptance` 后放行就绪关卡。

**Tech Stack:** GitHub Actions、Python 3（`.github/release-drafts/*.py` 与其 unittest）、Node 22.23.4 + npm 11.19.0、nfpm、dpkg-deb、rpm、appimagetool、zstd、flatpak/ostree（GNOME 51）、WiX、hdiutil。

**Spec:** `/home/hyjing/Code/intgral/.dev/work-items-agent-first/handoff-release-package-builtin-agent.md`（#204），以及第 1 节负责人决定。

## 0. 已核实的现状（2026-12-14）

- 候选已推送：`feat/work-items-agent-first-p2t3` = `bdcdd835`。`develop` = `4d7eeb30` 是 #101（`feat/work-items-91` @ `294f4c5b`）的 squash，`294f4c5b` = 候选起点 `97cc178a` + 3 个提交。
- 候选/`develop` 的 Platform 是 `bf8988db`；`main` 准入只认 `ENGINE_REV = e8c576e`（新 15 个提交）。已批准的 Platform 资格产物 `16469545983` **2026-12-17 23:40 UTC 过期**。
- 服务端只有 `production`/`staging` 环境和 `PLATFORM_EVIDENCE_TOKEN`。`desktop-release.yml` 只允许 actor `61653609` 从受保护 `main` 第一次尝试发起，不可重跑。
- 八条通道都在注册的 `desktop-build.yml` 里，统一由 `linux_tarball_policy.json` 的 `enabled`（现为 false）开关，都在环境 `intcad-linux-tarball-approval` 下，各有运行钉值密钥：`INTCAD_LINUX_{TAR,DEB,RPM,APPIMAGE,ARCH,FLATPAK}_ENVIRONMENT_PIN`、`INTCAD_MSI_ENVIRONMENT_PIN`、`INTCAD_DMG_ENVIRONMENT_PIN`。
- 批准产物必须含本 run 的 `binding` 并与本 run 的二进制摘要一致（`make_linux_tarball.py:538-550`），产物须来自本仓库 `main` 上的某次 run（`linux_tarball_workflow.py:585-610`）。仓库里没有任何 workflow 生产它们。
- 各通道输入（详见调查报告）：tar（批准 + 附加，工具 tar/gzip，自托管冒烟 runner `intcad-tar-smoke-jammy-v1`）；deb（nfpm、dpkg-deb、`nfpm.yaml`、`postinst.sh`）；rpm（nfpm、rpm、rpm2cpio、`nfpm.yaml`、`postinst.sh`）；AppImage（appimagetool、runtime、unsquashfs、`AppRun`）；Arch（`approval.json` + zstd，消费 tar）；Flatpak（`approval.json`、flatpak、ostree、metadata、GNOME 51 runtime ABI，消费 tar）；MSI（kit：wix.exe、package.wxs、扩展 DLL、wxl、ico、RTF；files 含 `mastra-agent/**` 与 `vc-runtime-accepted.json`）；DMG（kit：hdiutil；files = 整个 `Intcad.app`）。
- `release_readiness` 也在该环境下，需 `INTCAD_RELEASE_ACCEPTANCE_PIN` 指向 `intcad-product-acceptance`（八格式 install/run/upgrade/login/agent/recovery 全 PASS），由负责人依据审过的证据提供。流水线无签名环节。
- v0.1.3 的 MSI 未签名，macOS 仅 ad-hoc 签名，未公证。
- 应用找助手：Linux `<前缀>/lib/intcad/mastra-agent`，Windows `<exe 目录>/mastra-agent`，macOS `Contents/Resources/mastra-agent`（`packaged_runtime.rs:201`）。

## 1. 负责人决定（2026-12-14）

- **D1 分发权利：可以分发，先对账。** Task 5 对账写全后由负责人签收；签收前包只称“候选”。
- **D2 解冻：Linux、Windows、macOS 都解冻。** #15 的 `approvals` 不动。受保护流水线不调用 `develop` 的 `package.sh`/`package.ps1`/macOS `package.sh`，它们暂不恢复；需要时另提。
- **D3 钉值：先合进 `develop` 再钉。**
- **D4 范围：八种格式一起做**，目标过 `release_readiness`。
- **D5 冒烟 runner：负责人去查。**
- **D7 签名：都不签名。**
- **macOS：暂无验收机器**，除 Mac 实机验收外全部完成；就绪关卡因此停在 macOS 未运行，报告明说。
- **追加：** 任务完成后按 wiki 仓库（`intcad-doc`）规则更新文档（Task 15）。
- D6（Linux UAPI 署名）待 Task 5 方案签收。

## Global Constraints

- 合并进 `main`/`develop`、发布：每次先问负责人。`desktop-release.yml` 同一候选最多一次，成功不重跑，由负责人发起。
- 调单平台先走单平台路径（本地构建、本机测试机、单平台 dispatch），不用三平台构建迭代。
- 不碰 #15：`mastra/` 运行时与 `policy.json` 的 `approvals`。不向外部代理/外部 MCP 开放 Work Items 工具（S1，#194）。
- Node 固定 22.23.4、npm 11.19.0；Node 归档对照 nodejs.org `SHASUMS256.txt`（Linux x64 归档 `1805bcd3…`，可执行文件 `94efd062…`）。所有打包工具按版本 + SHA-256 钉住。
- 密钥、令牌不进日志和证据；团队沟通中文，仓库内维护文档英文。
- 本机规则：`/home/hyjing/Code/intgral/.opencode/AGENTS.md`。每个任务一次全新任务审查（Spec + Quality），整条线一次最终审查；L3（发布安全）加 Astra 审。

## Review Focus

1. 助手目录缺任一必需文件时，打包输入 workflow 必须失败，不能产出半个包 —— Task 7 测试。
2. 附加产物混入凭据、`.npmrc`、登录缓存或 `ee/` 内容时必须拒绝 —— Task 7 用 `agent-package.mjs check` + 扫描。
3. 运行钉值写错 run、attempt 或 binding 时必须拒绝，不能退回旧产物 —— Task 9 测试。
4. 批准产物必须能被 `main` 上现有的校验函数原样接受（不改校验去迁就生产者）—— Task 7/8 用现有校验函数做测试判据。
5. 安装后的应用必须在包内位置找到助手，而不是 PATH 或开发覆盖 —— Task 13 检查。

---

## 阶段 A：源码侧（`develop`）

### Task 1：候选合进 `develop` —— 审查 PASS，PR #209 待负责人批准合入

- [x] 新分支 `release/wi-agent-first-into-develop`（worktree `/home/hyjing/Code/intgral/intcad-client-rel-agent`）：合入 `294f4c5b`（3 个提交，自动合并无冲突）→ `06980584`；再以“树不变”合并 `develop` → `3326ac5a`（前提已核：`develop` 树 = `294f4c5b` 树，且 `294f4c5b` 已在历史中）。
- [x] 控制器套件 `suite-06980584.log`：全部 rc=0，whole-host 967 + 已知 3 项失败。
- [x] 任务审查 PASS（非阻塞：`panel.rs` goal_ack_loss 的 uncertain 分支提前返回，属 #101 代码，记为后续）；PR #209。
- [ ] **负责人批准后**合入。

### Task 2：Platform 依赖升到 `e8c576e` —— 审查 PASS（`7a7b369b`、`c23be25f`、`9e8826ef`），PR #210（叠在 #209 上）待负责人批准合入

**Files:** `desktop/Cargo.toml:49-54`（六个 `rev`）、`desktop/Cargo.lock`。

- [ ] 在 Task 1 分支之上新分支 `release/platform-e8c576e`：六个 `rev` 换成 `e8c576e144d40e69d2875eac7c4b4da5d28adede`，更新锁文件（只动这六个 git 源）。
- [ ] 控制器套件 + Linux release 构建 + Windows 交叉构建（本机 xwin）。期望与 Task 1 相同。
- [ ] 任务审查；PR → `develop`；**负责人批准后**合入。

### Task 3：恢复内置助手构建入口 —— 审查 PASS，PR #208 待负责人批准合入

- [x] 分支 `release/unfreeze-builtin-agent`（worktree `/home/hyjing/Code/intgral/intcad-client-rel-unfreeze`，基于 `origin/develop`）提交 `a63620da`：四个入口恢复为 donor 字节（摘要 = `SOURCES.tsv` 来源摘要），`SOURCES.tsv` 四行改 `verbatim`；INT-1510 控制器改钉恢复后的脚本；文档同步。
- [x] 证据：Linux x64 构建 exit 0、check ok（`agent-build-linux.log`）；冒烟 28/28（`agent-smoke-linux.log`）；INT-1510 测试 16 OK；attribution 15 OK。
- [ ] 任务审查（Sol，`ses_d8a0268dbffeOvMEWF2D9usb8c`）；PR → `develop`；**负责人批准后**合入。

### Task 4：Windows 与 macOS 助手的单平台验证 —— Windows 完成，macOS 仅构建

**结果（12-14）：** 三平台交叉构建都 exit 0、check ok（`agent-build-{win-x64,macos-arm64}.log`；官方 `node.exe` `dccc52de…`、darwin `node` `2cc28a18…`）。Windows 测试机 `agentwin`：本机 `check` 通过；冒烟在**未装 VC++ 运行库**时 0/28（`ERR_DLOPEN_FAILED`，`win-agent-smoke.log`），装上官方 VC++ x64 14.44.35211（微软签名有效）后 **28/28**（`win-agent-smoke-vc.log`）。macOS 冒烟 NOT_RUN（无 Mac）。


- [ ] Windows：在 Linux 上用 `agent-package.mjs build --target x86_64-pc-windows-msvc --node <校验过的 node.exe>` 交叉构建（官方 `node-v22.23.4-win-x64.zip`，对照 `SHASUMS256.txt`）；在本机 Windows 测试机（独立 `--task`）上跑 `check` + `agent-smoke.mjs`。
- [ ] macOS：同法交叉构建 `aarch64-apple-darwin`（官方 `node-v22.23.4-darwin-arm64.tar.xz`）并跑 `check`；冒烟需 Mac，记为 NOT_RUN，由 Task 7 的 macOS runner 在受保护 run 中执行。
- [ ] 记录三平台 `agent.json` 要点与目录摘要。

### Task 5：许可与署名对账（D1、D6 签收用）

**Files:** `desktop/packaging/mastra/` 下的助手 notice 定稿；`desktop/SOURCES.md` UAPI 行。

- [ ] 处理构建报告的 19 个无根许可文件的包（`@ai-sdk/provider-utils`×3、`@ast-grep/napi-linux-x64-gnu`、`@aws-sdk/*`×3、`@libsql/*`×4、`@standard-community/*`×2、`agent-base`、`https-proxy-agent`、`data-uri-to-buffer`、`js-tiktoken`、`promise-limit`、`undici-types`）：逐条找到上游许可文本并记录来源；Windows/macOS 的原生包同样列出。
- [ ] 非 MIT/ISC/BSD/Apache 的 5 个（BlueOak×3、AFL/BSD、0BSD）确认条款；Node 22.23.4 LICENSE 与包内 Node 一致；会话适配署名（Mastra AI and contributors; modified by Intcad）。
- [ ] 产出 `MASTRA-AGENT-THIRD-PARTY-LICENSES.txt`、`MASTRA-AGENT-NODE-LICENSE.txt`，以及 UAPI keycode 表的处理方案。
- [x] **生成器已完成：** PR #211（叠在 #210 上；审查三轮后 PASS）。674 个 crate、328 段许可全文；73 个 crates.io 包本身不带许可文件，列为待负责人签收的例外。应用内显示仍是 Platform 的文本，是否改由负责人定。
- [ ] **产品自身的第三方许可（12-14 新发现）：** 包内 `share/doc/intcad/THIRD-PARTY-LICENSES.txt` 与应用内“关于 / `intcad-cli licences`”现在只有 Platform 的 `solidcraft_engine::licences`（537 个 crate，生成器 `cargo xtask licences` 不在 Platform 仓库）。客户端 `Cargo.lock` 的 656 个 crates.io 依赖中 **191 个不在其中**（如 atk、cairo-rs、cookie、flate2、dirs 7 等），另有 git 依赖 solidcore（intgral-ai、tangency-labs）。需要：在客户端加按 `Cargo.lock` + 各 crate 自带许可文件生成全量清单的工具（格式沿用 Platform 文本），产出包内文件；应用内显示是否同步改，交负责人定。
- [ ] **MSI 许可页文本（A5 审查发现）：** `INTCAD-LICENSE.rtf` 呈现的是缩短的协议，未指明所同意的就是 `VC-RUNTIME-TERMS.txt`（donor 合规记录也写明“呈现最终文本前须改正”）。启用 MSI 前须改为呈现或明确纳入已确认条款，并核对渲染结果；改动文本交负责人与 PP 确认。另有渲染缺陷：RTF 源里 `mastra-agent\\\vc-runtime-receipt.json` 中 `\\` 是字面反斜杠、`\vc` 被当成一个（未知）控制字吞掉，渲染出的路径错误。PP 11-27 的确认覆盖 `VC-RUNTIME-TERMS.txt` 文本本身；改版许可页只需批准新页面措辞。安装目录根的 `LICENSE-MIT`/`LICENSE-APACHE`/`THIRD-PARTY-LICENSES.txt`（`solidcraft.wxs:154-157` 要求）须由打包输入流程从 `assets/render/notices/` 与 #211 的文件提供。
- [ ] 交负责人签收 D1、D6。

## 阶段 B：发布控制面（`main`）

设计：`/home/hyjing/Code/intgral/.dev/release-builtin-agent/design-package-inputs.md`（Sol 设计，12-14）。工作区 `/home/hyjing/Code/intgral/intcad-client-rel-main`。`main` 测试基线：release-drafts 402 OK（17 跳过）；scripts 426 中 1 失败 + 4 错误，均为本机缺 shellcheck/actionlint/凭据环境。

**负责人 12-14 追加决定：** ① 原生通道校验器放宽（只在 `mastra-agent/` 下允许空文件与 `$`）；② Windows 随包附带官方 VC++ x64 运行库（走客户端现有 `runtime_terms.rs` 机制：`VC-RUNTIME-TERMS.txt` + `vc-runtime-receipt.json`，MSI 许可页即同意）；③ Flatpak 加 `--share=network`，其余权限保持 v0.1.3 最小集。

**已证实：** 干净 Windows 上助手因缺 `VCRUNTIME140.dll`（`@libsql`、`@ast-grep` 原生模块）**完全起不来**（`ERR_DLOPEN_FAILED`，冒烟 0/28）。

### Task A5：迁入 VC++ 运行库材料（客户端 `develop`，新 PR）
donor `70e6855` 已有完整方案（提交 `7ea021a51f` 起）：`packaging/windows/{VC-RUNTIME-TERMS.txt,VC-RUNTIME-NOTICE.txt,INTCAD-LICENSE.rtf,vc-runtime-files.json,vc-runtime.ps1,vc-runtime-compliance.md,agent-runtime-probe.mjs,agent-acp-probe.mjs}`。钉值：`VCRUNTIME140.dll` 14.52.37029（`eb1ee979…`，取自 VS 2026 `VC\Redist\MSVC\14.52.37025\x64\Microsoft.VC145.CRT`），**放在两个原生模块目录旁**（`@libsql/win32-x64-msvc/`、`@ast-grep/napi-win32-x64-msvc/`；只放 `node.exe` 旁在干净机上不生效）。许可：负责人 11-27 记录 PP 为 Community 许可人并承担再分发责任，PP 已确认条款文本。
- [x] 已实现 `df1b1fde`（分支 `release/vc-runtime-intake`）：8 个文件逐字节迁入。审查中。
- B4 须处理：① 包内必须有 `mastra-agent/VC-RUNTIME-TERMS.txt`（`runtime_terms.rs:96` 缺则拒启），生产流程要检查；② `solidcraft.wxs:70,175` 在 `HasMastraAgent=1` 时要求 `-d LicenseRtf`、`-d AssentPath`，核对 `main` 的 `produce_msi` 是否传入。

### Task B0：原生通道校验器兼容内置助手（独立分支 `release/native-agent-paths`）
- [ ] 测试先行：`native_package_workflow.py:110-126` 的 `files` 校验在 `mastra-agent/` 前缀下接受 size 0 与文件名含 `$`；前缀外规则不变；逐字节回读仍覆盖这些文件；MSI/DMG readback 同步。
- [ ] 审查（L3，Sol + Astra）；PR → `main`，负责人批准合入。

### Task B1：`load_release`（`package_inputs.py`）
- [ ] 按设计“Run and implementation”节：按 run id 读取发布 run 的 `intcad-release-admission`、Linux payload + receipt、两个 native payload + receipt；校验 run/attempt/actor/workflow/SHA/过期/摘要；fixture 测试含错 run、过期、成员不符。

### Task B2：工具锁与 `build_agent`
- [ ] `package_tools.lock.json`：Node 三平台归档摘要、npm 11.19.0、Jammy 快照工具（tar/gzip/dpkg-deb/rpm/rpm2cpio/unsquashfs/zstd/flatpak/ostree）、nfpm 2.47.0、appimagetool 1.9.1 + type2-runtime 20251108、WiX 5.0.2 三个 nupkg、VC++ x64 app-local DLL（取自 windows-2025 VS redist 目录，按摘要钉）、macOS hdiutil（按 OS build 钉）。
- [ ] `build_agent(target)`：build + check + smoke；Windows 把 VC++ DLL 与 `VC-RUNTIME-TERMS.txt`、`vc-runtime-receipt.json` 放在 `mastra-agent/`（Windows 冒烟须在**未装** VC++ 的环境下通过）。

### Task B3：Linux 四格式（tar/deb/rpm/AppImage）组装
- [ ] 以 `linux_tarball_workflow._validate_approval`/`_check_auxiliary`、`make_linux_tarball.validate_format_approval` 与实际 producer 回读为判据；`share/doc` 来源见设计表（`THIRD-PARTY-LICENSES.txt` 用 Task 5 的客户端全量文件）。

### Task B4：Arch/Flatpak（含网络权限、runtime ABI 记录、预测 tar 摘要）与 MSI/DMG 组装
- [ ] 判据：`linux_tar_formats.prepare_format` 与两种回读、`native_package_workflow.extract_materials` 与 MSI/DMG 回读。

### Task B5：`package-inputs.yml` + `owner_runtime_pin.py`
- [ ] 守卫同 `desktop-release.yml`；产出审阅摘要；`compute_pins` 输出八个环境密钥 JSON，测试八种钉值校验、混 run、上传不全。

### Task B6：验收记录上传 workflow（`package-acceptance.yml`）
- [ ] 打包负责人审过的 `intcad-product-acceptance`；fixture 测试合格、字节变化、DMG `NOT_RUN`（就绪关卡应拒绝）。

### Task B7：源码钉值、Platform 资格刷新、打开开关（负责人批准后）
- [ ] 同原 Task 6/9：`SOURCE_*` 指向合入后的 `develop` 提交；为 `e8c576e` 刷新 Platform 资格（旧产物 12-17 过期）；`linux_tarball_policy.json` 置 `enabled: true`。B1–B7 合成 PR → `main`，负责人批准合入。

## 阶段 C：运行与验收

### Task 10：服务端配置（负责人）

- [ ] 建环境 `intcad-linux-tarball-approval`，负责人为必需审批人。
- [ ] 确认冒烟 runner `intcad-tar-smoke-jammy-v1` 与 `/control/smoke-control.json`（摘要 `87a285…`）在线；不在线则 Task 11 不能开始。

### Task 11：一次受保护发布 run

- [ ] 负责人发起 `desktop-release.yml`（一次）。三平台编译完成后，打包通道停在环境审批。
- [ ] 发起 `package-inputs.yml`（`release_run_id` = 本 run）；成功后用 `owner_runtime_pin.py` 生成八份钉值，负责人写入环境密钥并批准各通道。
- [ ] 记录 run 链接、八个包的 artifact id、SHA-256、binding。

### Task 12：（并入 Task 11）

### Task 13：安装验收（七种格式，macOS 除外）

- [ ] 每种格式在对应测试机（独立 `--task`）：Ubuntu 22.04（deb、tar、AppImage）、Fedora（rpm）、Arch（pkg）、Flatpak（GNOME 51 runtime）、Windows（MSI）。
- [ ] 六项检查：install、run、upgrade（从 v0.1.3 对应格式升级）、login（签入）、agent（助手页显示内置助手；Tickets“新建目标 → 交给助手”，助手接手开始工作）、recovery（卸载/重装后用户数据保留）。
- [ ] 每格式写 `evidence/<format>.json`（`kind: intcad-client-package-product-evidence`），macOS 标 NOT_RUN。由负责人决定是否以七格式证据生成 `intcad-product-acceptance`（八格式要求下就绪关卡会拒绝）。

### Task 14：回传 #204

- [ ] 评论：八个包的位置、SHA-256、源码提交；`mastra-agent/` 清单摘要（Node、`agent.json` 要点、SDK 版本）；验收结果；未完成的关卡（D1 签收、D6、签名、macOS 验收、就绪关卡），明说“候选”或“可发布”。

### Task 15：按 wiki 仓库规则更新文档（负责人追加）

- [ ] 读 `intcad-doc` 的文档维护标准（`docs/system/repository-workflow.md#documentation-navigability-standard`）、文档生命周期/发布规则、根 `AGENTS.md` 列的 Google 技术写作原文。
- [ ] 更新受影响主题：发布/打包流程、内置助手分发、本次候选的分发记录（参照 v0.1.3 distribution record）；在 `intcad-doc` 开 PR，记录查阅的章节/URL 与 wiki `/revision.txt` 的 SHA。合入前问负责人。

### Task 16：收尾

- [ ] 回收本任务的 worktree（`intcad-client-rel-agent`、`intcad-client-rel-unfreeze` 等）、构建目录（`.dev/rel-agent-target`）、测试机；保留证据；报告释放空间与保留资源。

## 进度快照（2026-12-14 23:30 UTC，覆盖上文各 Task 标题里的旧状态）

- 阶段 A 全部合入 `develop`：#208 `b292881a`（Task 3）、#212 `f28b4e2d`（A5）、#209 `658cb7e6`（Task 1）、#210 `17d69128`（Task 2）、#211 `ee4c57f9`（Task 5 生成器）。`develop` 头 = `ee4c57f90fd68714b79f6968f1ea3aad4720c34d`。
- B0：PR #215 → `main`（`75e4ab14`，任务审查 PASS，Codex 无意见），待负责人批准合入。
- B1：PR #219 → `main`（`36f2bc1d`，任务审查 PASS，463 测试），Codex 审查中，待负责人批准合入。
- B2：分支 `release/package-tools`（叠在 B1 上），实现中；简报 `.dev/release-builtin-agent/brief-B2-tool-lock-build-agent.md`。
- Task 5 余项（助手 npm 许可、Node LICENSE、UAPI 署名）：分支 `release/agent-licences`（`intcad-client-rel-licences`），实现中。
- 对五个 `develop` PR 的合并授权已用完；合入 `main`、三平台构建、发布仍需单独批准。

## 负责人决定（2026-12-15，覆盖上文冲突之处）

- 去掉自托管 runner：tar 冒烟改到托管 `ubuntu-22.04`（#222 已合入 `main`）。
- 取消审批环节：删除 `intcad-linux-tarball-approval` 环境与九个手写钉值；同一次 run 内由作业生成打包输入。GitHub Team 私有仓库不支持必需审批人。
- 取消发布前产品验收；run 跑完直接公开发布；DMG 不标 NOT_RUN，团队发布后测试，有问题单独重打该格式。
- 签名密钥：从已归档旧仓库迁到 `intcad-client` 的 `release-signing` 环境，验证 run `49441967975` 通过。
- VC++ DLL 从托管 Windows 机器的 VS 安装目录取并校验（摘要、大小、版本、微软签名）；但 `windows-2025` 已换 VS 2027，来源待定（三选一：vs2026 标签 / PP 私下提供 / 采用 VS 2027 版本并重审）。
- Windows 冒烟：托管机器上跑并证明 DLL 从助手目录加载；发布后用本机干净虚拟机实测 MSI。
- macOS：照 v0.1.3 做临时签名（不附权限声明），通道相应修改。
- 去掉 `hono-openapi` 及其独占依赖（PR #229）；`promise-limit` 作为例外待负责人签字。
- 收不到这次更新的平台（macOS 通用版/Intel、Linux aarch64、Windows x86/ARM64、便携版、exe、Snap、Arch/FreeBSD 应用内、Flatpak 应用内）：接受，发布说明写明。不把 ARM64 DMG 冒充通用版。
- 发布说明由我起草，负责人审定后合入 `develop`。
- 生产账号配置沿用旧仓库变量 `INTCAD_PRODUCTION_ACCOUNT_CONFIG` 的三项值（负责人确认未变）。
- 工作区迁到 `.worktrees/`：`client-204-*`。

## 负责人决定与进展（2026-12-15 续）

- 正式发布推迟到 1 月初（Blacksmith 免费额度重置后）；先做其他工作。本机预演的包可用于 Work Items 验收（负责人批准）。
- 接受设计 Q2 残留风险；#227 已合入 `main`（`ffd7ab84`）。
- VC++ DLL：不需要 PP。审过的 `VCRUNTIME140.dll` 14.52.37029（`eb1ee979…`，176,488 字节）与 VS 组件包 `Microsoft.VC.14.52.CRT.Redist.X64.base` 14.52.37029 中 `Contents/VC/Redist/MSVC/14.52.37025/x64/Microsoft.VC145.CRT/vcruntime140.dll` 逐字节相同；包 URL `https://download.visualstudio.microsoft.com/download/pr/aad09a18-fd5d-45d3-91e5-9fc87e932d9f/40d09d7e3ee369b84c7fb47cb76e773c54f2614e24d72fbcbf38a3821f67f86b/Microsoft.VC.14.52.CRT.Redist.X64.base.vsix`，SHA-256 `40d09d7e3ee369b84c7fb47cb76e773c54f2614e24d72fbcbf38a3821f67f86b`（来自 VS 18.13.1 渠道清单）。工具锁改为按 URL 下载，去掉 `vc_runtime` 导出作业。
- Flatpak 打包 Git 2.56.1（kernel.org 源码包，在钉住的 GNOME SDK 内构建）；源码包作为发布附件；Work Items 标"预览"。
- Flatpak 打包 Git：PR #235（不含发布约束改动）。"发布约束要求附 Git 源码包"的提交 `cf9cb2a2` 保存在本地分支 `release/git-source-contract`（`.worktrees/client-204-flatpak-git`），**必须与 1 月重签 `platform_eligibility_approvals.json`（新源码钉值 + 新 Platform 证据 + 新约束摘要 `7d8eba61…`）同一个 PR 合入**；在此之前打包开关保持关闭。
- 已合入：#227 `main` ffd7ab84，#231 `main` a9dd966e，#233 `main` 2ddb4c19，#232 `develop` 8b59a269，#229 `develop` 9d647860，#220 `develop` 524a27e4。
- 本机 Linux 预演包：`.dev/release-builtin-agent/rehearsal/9d647860…/`（六种格式，源码 `develop` 9d647860；Flatpak 不含 Git）。
- 2026-12-15 续：#235 `05a4c4c5`、#236 `9fc93176`、#239 `288df223` 合入 `main`；#240 `8d701baa`、#232 `8b59a269` 合入 `develop`。
- R3 Windows 预演（源码 `develop` 8d701baa，`main` 288df223）：新 MSI `rehearsal/8d701baa…/`，`170c3320…`，取代 R2 用于 Work Items 验收。场景 5 失败：已发布 0.1.3 MSI 自带条款检查，`/passive` 应用内更新回滚；完整界面安装可行。**负责人决定：尚在试用阶段，不处理应用内更新兼容性；别名照常发布；发布说明加一段 Windows 手动安装说明。**
- 发布说明 PR #263（`develop`，待负责人审定措辞）。
- 2026-12-15 续：#264 `c352f28c`（T3 正式版构建变量与构建信息核对）、#265 `eda10a9b`（CI 超时 15 分钟）、#267（T4 正式发布冷构建、精确缓存键）合入 `main`。#263 发布说明待负责人审定措辞。
- 待负责人答复：费用建议第 2 条（助手构建与打包输入从 macOS 挪到 Linux）；旧仓库 `intcad` 存储清理（约 $30/月）。
- 2026-12-15 续：负责人同意 macOS 助手改在 Linux 交叉构建、打包输入在 Linux 生成；旧仓库存储已于 12-06 清理（无需处理）；#263 获批，已 `@mergifyio queue`。发布说明里给管理员的 0.1.3 静默卸载命令未实测，移动候选钉值前须在本机 Windows VM 验证或删去。实测冷编译：Windows 81 分钟、macOS 约 10 分钟、Linux 约 30 分钟。
- 2026-12-15 续：#263 `9749ed57`（发布说明）合入 `develop`；#271（T5 工具锁：minisign 0.12、zsyncmake、Apple 平台签名规则）合入 `main`。负责人批准 Windows 编译三项优化（Blacksmith 大机器待 1 月预演；杀毒排除与链接器本机实测中；reuse_run_id 随 T11）。
