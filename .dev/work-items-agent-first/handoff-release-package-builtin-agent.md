# 交接：让可发布的安装包带上内置助手（Linux x64、Windows x64）

日期：2026-12-14。写给接手的 agent；你没有之前的上下文，需要的都在这里。
跟踪 issue：intgral-ai/intcad-client#204。

## 1. 要达成什么

发布流水线为 Work Items 候选源码产出**可安装、可发布**的 Linux x64 和 Windows x64 安装包，
包里带内置助手（`mastra-agent/`）。产出后通知 Work Items 这条线（见 §7），由它用这些包做
真实窗口验收。

**不要的东西（产品负责人 12-14 明确）：** 不做“只供内部验收”的特殊版本。验收对象必须就是
能发布的包和功能。

## 2. 为什么需要

- agent 优先的 Work Items 功能里，助手用的工具（`work_item.create`、`start_contribution`、
  `save`、`check`、`close_goal`、`deliver_goal` 等）**只交给安装包自带的内置助手**：
  `desktop/crates/ui-egui/src/agent_chat/acp_client.rs` 的 `start_packaged`（约 349 行），
  工具清单经 `_meta.intcad.cadBridge` 下发（约 583 行）。
- 应用怎么认内置助手：可执行文件旁边（按 `packaged_runtime::roots_named` 的规则）有
  `mastra-agent/` 文件夹——`agents.rs` 的 `packaged_builtin`；启动前 `acp_client.rs` 的
  `packaged_agent`（约 408 行）要求这些文件齐全：
  `node`（Windows 为 `node.exe`）、`agent/main.mjs`、`agent.json`、
  `node_modules/@mastra/code-sdk/package.json`、
  `node_modules/@agentclientprotocol/sdk/package.json`。
- 外部代理（试过 OpenCode）只能走 `intcad-cli mcp --connect`，工单写入被拦
  （`UNSUPPORTED_CAPABILITY`）、测量被拒（`AUTH_UNAVAILABLE`）。这是既定设计（S1，#194），
  **不要去放开它**。
- 所以没有带内置助手的包，A01–A07 和面板设计 §8 的第 1、3、4 项在真实窗口里无法验收。

## 3. 现状（已核实的事实）

标 ✔ 的是控制器亲自核对过的；标 ◇ 的来自只读调查（DeepSeek explore），请你动手前自己再确认。

### 3.1 以前怎么带上的
- ✔ 已发布的 v0.1.3 Linux 包（`intgral-ai/intcad-releases`，`intcad-0.1.3-linux-x86_64.tar.gz`）
  里有 `lib/intcad/mastra-agent/{node,agent.json,agent/main.mjs}` 和 `bin/intcad-cli`，
  没有 `mastra/runtime.json`。
- ◇ 它是原单仓库（本机 `/home/hyjing/Code/intgral/intcad`，tag `v0.1.3`）的
  `.github/workflows/release.yml` 现场构建的：
  `node packages/mastra-runtime/scripts/agent-package.mjs build --target <triple> --out …`
  加 `agent-smoke.mjs`，再由 `packaging/mastra/stage-agent.sh` 放进包
  （Linux 落在 `usr/lib/intcad/mastra-agent`）；Windows 用 `package.ps1 -WithMastraAgent`，
  macOS 用 `--with-mastra-agent`。环境变量 `SOLIDCRAFT_WITH_MASTRA_AGENT=1`。

### 3.2 两样东西别混淆
| | 内置助手 `mastra-agent/` | 工作流运行时 `mastra/` |
|---|---|---|
| 作用 | 助手本身；Work Items 工具走它 | 另一套执行方式 |
| #15（分发许可审查）| ✔ 不受其管：`desktop/packaging/mastra/stage-agent.sh` 注释写明“不经过审批，也不增加审批” | ✔ 受管：`packaged_runtime.rs` 批准清单为空时拒绝启动 |
| 本任务 | **要带上** | 不涉及，保持原样 |

### 3.3 intcad-client 仓库现在的状态
- ✔ `develop` 树里构建/打包入口被 INT-1501 冻结：
  `desktop/packages/mastra-runtime/scripts/agent-package.mjs`（开头 `process.exit(78)`）、
  `desktop/packaging/mastra/stage-agent.sh`（`exit 78`）、
  `desktop/packaging/windows/package.ps1`（直接 throw “on hold”）、
  `desktop/packaging/macos/package.sh`（拒绝）。
  `desktop/packaging/linux/package.sh` 只做只读预检，x86_64 时要求
  `$CARGO_TARGET_DIR/mastra-agent/x86_64-unknown-linux-gnu/node` 等文件存在。
- ✔ `desktop/packages/mastra-runtime/private-linux/`（INT-1510）：离线构建 Linux x64 内置助手到
  隔离目录；README 写明“不是已安装或批准分发的 Agent”，首次真实 `build` 前要先审查控制器。
- ◇ `desktop/packaging/mastra/AGENT-SOURCE-INTAKE.md`、`desktop/SOURCES.md`（约 186–246 行）：
  入口冻结“没有开关或环境变量可绕过”，任何生产接线或分发使用“需要单独决定”；历史上内置助手
  只为 Linux x86_64 构建过；Linux UAPI 署名等分发关卡仍未完成。
- ✔ `main` 分支是另一棵树（发布控制面）。`.github/workflows/desktop-release.yml` 调用
  `desktop-build.yml`；`.github/scripts/desktop_build_policy.py` 把源码钉在
  `SOURCE_REF = refs/heads/int1501/desktop-test-0.1.4`、
  `SOURCE_COMMIT = acfca17121591acb2c7096188ce6679698c72783`。
  这个提交**不在 `develop` 的历史里**，不含 Work Items 的改动。
- ✔ `main:.github/release-drafts/linux_tarball_policy.json` 的 `"enabled": false`。
- ◇ 因此受保护构建目前只产出 `intcad`、`intcad-cli` 两个二进制和编译证据，**不产出任何安装包**；
  MSI / DMG 也受这个开关控制。
- ◇ `main:.github/release-drafts/make_linux_tarball.py`（约 70–100 行）**要求** tarball 里有
  `lib/intcad/mastra-agent/` 的那组文件和许可文本；这些字节只能来自经负责人批准的附加产物
  `intcad-client-linux-tarball-auxiliary`（`linux_tarball_workflow.py`，环境
  `intcad-linux-tarball-approval`），目前没有任何流水线生成它。
- ◇ Windows：`native_package_readback.py` 按清单里有没有 `mastra-agent/agent.json` 设置
  `HasMastraAgent`；文件表来自 `INTCAD_MSI_ENVIRONMENT_PIN` 批准。仓库里没有 Windows 版内置助手
  的构建路径（`node.exe` + SDK 树）。
- 未能确定：负责人侧的环境密钥/批准产物（`INTCAD_LINUX_TAR_ENVIRONMENT_PIN`、
  `INTCAD_MSI_ENVIRONMENT_PIN`、`INTCAD_RELEASE_ACCEPTANCE_PIN` 等）是否已在服务端存在。

## 4. 需要补上的缺口

1. **内置助手的字节**：Linux x64 版（INT-1510 的离线构建是现成的受控路径）和 Windows x64 版
   （目前没有路径，历史上要在 Windows 上构建）。
2. **批准与接线**：把这些字节作为经批准的输入接进 Linux tarball 和 MSI 的打包（附加产物 +
   环境钉值），并打开打包开关。
3. **源码钉值**：受保护构建要指向包含 Work Items 的提交（见 §6 的候选），而不是 `acfca171`。
4. **分发关卡**：`SOURCES.md` 里列的未完成项（打包字节的署名回读、Linux UAPI 署名等）。

每一项都涉及冻结的脚本或受保护的发布流程，**动之前要拿到产品负责人对那一步的明确授权**。

## 5. 约束

- 以下由产品负责人保留，每次都要问：合并进 `main`、发布；触发 `desktop-release.yml` /
  `desktop-build.yml`（同一个候选最多一次，成功的不重跑）。
- 调某个平台时先走单平台路径（本地构建，或 `diagnostic-package.yml` 这类只跑 Linux 的
  workflow），不要用三平台构建来迭代。
- 不要绕过 INT-1501 的冻结（它没有开关）；解除冻结是一个需要负责人决定的动作。
- 不要动 #15 的关卡（`mastra/` 运行时、`packaging/mastra/policy.json` 的 approvals）。
- 不要把 Work Items 工具开放给外部代理或外部 MCP（S1，#194）；通用写入锁保持开启。
- 密钥、令牌不进日志和证据；团队沟通用中文。
- 本机规则见 `/home/hyjing/Code/intgral/.opencode/AGENTS.md`（构建目录、worktree、清理纪律）。

## 6. Work Items 候选（要被打包的源码）

- 仓库 `intgral-ai/intcad-client`，分支 `feat/work-items-agent-first-p2t3`，
  候选 `bdcdd835b614fa000da6d7f2aa2ae9b8044aa818`。
  本机工作区 `/home/hyjing/Code/intgral/.worktrees/client-154-agent-first`（干净）。
  **远端分支还停在 `f35365d`，候选尚未推送，也未合并进 `develop`**（推送和开 PR 需要负责人同意）。
- `develop` = `4d7eeb30`（已含 Work Items 基础部分 #145/#101；不含 agent 优先的计划 2–3）。
- 候选上的检查：项目层两种模式、clippy、应用/CLI/wasm 构建、UI 各组、MCP、打包和署名检查通过；
  全量 966 通过 + 3 项既有失败；页面测试 30/30。
- 钉值要指向哪个提交（候选分支本身，还是它合并进 `develop` 之后的提交），请和负责人确认。

## 7. 交付物和回传

完成后请提供（可以直接评论在 #204）：
1. Linux x64 和 Windows x64 安装包的位置（run 链接或文件路径）、各自的 SHA-256、构建所用的
   源码提交。
2. 包内 `mastra-agent/` 的清单摘要（Node 版本、`agent.json` 内容要点、SDK 版本）。
3. 安装后的自检结果：应用启动后助手页显示内置助手（不是“找不到代理”）；
   签入后在 Tickets 面板用“新建目标 → 交给助手”，助手能接手并开始工作。
4. 仍未完成的分发关卡清单（如果包只能算“候选”而不是“可发布”，请明说）。

Work Items 线收到后会在两台测试机上装这些包，继续计划 4：A01–A07、#145 的 case 8/10/11 和
#172 的复验、面板设计 §8 的盲测，以及 INT-1549 的结论。

## 8. 参考

- 账本（全部裁定和过程）：`/home/hyjing/Code/intgral/.dev/work-items-actions-evidence/review-followups.md`（末尾最新）。
- 计划 4：`/home/hyjing/Code/intgral/.dev/work-items-agent-first/2026-12-12-agent-first-plan-4-acceptance.md`；
  验收准备：同目录 `p4-prep/`；证据：`evidence/p4/bdcdd835…/{linux,windows}/`。
- 本机工作区已按新规则迁到 `/home/hyjing/Code/intgral/.worktrees/client-154-agent-first`（12-14）。之前的两台测试机
  （`…-p4-ln`、`…-p4-wi`）已删除；验收发布包时会在新路径下新建测试机。
- 本机真实窗口工具：`/home/hyjing/Code/intgral/.dev/e2e/bin/intcad-e2e`。它只部署主程序
  （Linux）或“仅含应用”的 MSI（Windows），**不带内置助手**；要验收完整包，需要另行把包装进测试机。
- 原单仓库（只读参考）：`/home/hyjing/Code/intgral/intcad`，tag `v0.1.3`。
- v0.1.3 发布包：`gh release view v0.1.3 -R intgral-ai/intcad-releases`。
