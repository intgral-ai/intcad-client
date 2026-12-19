# Intgral 本机 OpenCode 规则（仅本机，不提交）

本文件只对当前机器上的 OpenCode 会话生效。它不是团队公共规范，不进入 Git，
不推送到 PR，也不影响其他开发者。公共跨平台规则仍以仓库根目录的 `AGENTS.md`
为准。

## Intgral 本机工具

- Mergify 仅在 `/home/hyjing/Code/intgral` 目录树内启用；如果当前 shell 未加载
  direnv，用 `/home/hyjing/Code/intgral/.opencode/mergify-profile/bin/mergify` 执行。

## 独立任务工作区（本机）

- 每个项目只保留一个正式主仓库。并行任务从正式仓库创建原生 Git worktree，
  不另建临时 clone。确需独立仓库时先征得用户同意，约定隔离位置和回收条件。
- 归并旧 clone 前核对远端、PR、独有提交、stash、关联工作区及对象库依赖
  （含 alternates、浅克隆和部分克隆）。远端可恢复的源码只记录仓库、引用和已核验的
  提交号，不留重复备份。仅本地独有的修改在 `.archive/` 保留必要补丁或文件并验证
  可恢复性。迁移仍需使用的任务；原路径仍被依赖时保留。
- 主 checkout 保持为基线。开始独立任务前，在目标仓库运行 `git worktree list --porcelain`，
  确认仓库、基线及现有任务归属。已分配的工作区直接使用；新任务一任务一分支一工作区。
- 新工作区统一放在 `/home/hyjing/Code/intgral/.worktrees/` **直属一层**。
  目录名用 `<前缀>-<任务号>-<简述>`，无任务号时用 `<前缀>-<简述>`；
  用小写字母、数字和连字符，例如 `client-int1543-agents`、`doc-release-guide`。
  不再按仓库分层，不在 `intgral/` 根目录或主 checkout 内散放任务目录。
- 前缀：`intcad-client` → `client`，`intcad-server` → `server`，`intcad-platform` → `platform`，
  `intcad-doc` → `doc`，`intcad-releases` → `releases`，旧 `intcad` → `legacy`（仅历史维护）。
  其他仓库用明确的仓库简称。分支名遵循对应仓库规则，不用目录名覆盖分支名。
- 创建时设 `target="/home/hyjing/Code/intgral/.worktrees/$name"`，从已确认的基线创建：
  `git -C "$repo" worktree add -b "$branch" "$target" "$base"`。
  先确认路径和分支未占用，冲突时换名或核实归属。创建后用 `git worktree list --porcelain`
  和 `git -C "$target" rev-parse --show-toplevel HEAD` 核对实际路径、分支及起点，再从新路径工作。
- 迁移存量工作区须获授权。先排查 Agent、进程、E2E、路径依赖和未保存内容；
  占用或归属不明时原地保留。用 `git worktree move`，不用文件管理器搬目录；
  迁移后核对 Git 注册、HEAD、分支及 tracked、untracked、ignored 内容，记录新旧路径。
  历史审查材料与补丁归入 `intgral/.archive/`，不把独立仓库当作临时文件。

## IntCAD 桌面 E2E（本机）

只在**客户端**任务需要桌面/GUI 可用性、面板交互或截图验收时使用；普通代码编辑、
单测和无需 GUI 的工作照常执行。

- 入口固定为上层的 `/home/hyjing/Code/intgral/.dev/e2e/bin/intcad-e2e`；
  Windows 加 `--platform windows`。MCP 包装器是同目录的
  `intcad-e2e-mcp` 和 `intcad-e2e-mcp-win`。worktree 内没有 `.dev/e2e` 副本，
  不要假设相对路径存在。
- 源码取发起命令的 worktree 的绝对路径。CLI 默认解析
  `git rev-parse --show-toplevel`；需要显式时加 `--source <绝对路径>`。
  开始前记录 source、platform、task、VM 名和证据目录。
- 并行验收必须各自使用稳定、非共享的 `--task <name>`。task 名保持简短
  （建议不超过 20 个字符；VM 名会截断到 60 字符，长前缀可能造成误撞）。
  全局选项放在子命令前，例如 `intcad-e2e --source <路径> --task <name> status`；
  写成 `status --task ...` 会被静默忽略并回退到默认 `accept`。
  同一任务的 up、accept、control、shot、logs、stop、clean 以及 MCP 的
  `INTCAD_E2E_TASK` 必须沿用同一组 source+platform+task。
  不要让两个 agent 共用默认 `accept` 任务，也不要让一个会话的启动改写另一个
  会话的目标；重试可以复用本任务的 VM。
- 目标不可用：直接采用 MCP 返回的目标级错误和其中可执行的恢复命令，恢复后
  重试原工具。若调用在客户端层超时且没有任何工具结果，先重试同一工具一次；
  出现 `target unavailable` 后再执行恢复命令。禁止回退到宿主 niri 的键鼠或
  截图，不自动打开 viewer，不操作或清理其他任务的 VM、worktree 或证据。
- GUI/视觉 E2E 按下文的子代理分发指引选择执行者，验收任务与代码实现分开。
  视觉判断有争议时把截图与证据路径交回主会话和用户。
- 报告：运行 `accept`，阅读 `report.json` / `REPORT.md`，按步骤保留
  PASS、FAIL、BLOCKED、NOT_RUN 和证据路径；写明被测 commit、dirty 状态、
  平台、包类型（Linux 直接二进制；Windows 正式或 GUI-only MSI）和产物哈希。
  所有配置、截图、日志只留本机。
- 规则加载：`intgral/.opencode/opencode.jsonc` 用绝对 `instructions`
  指向本文件；`intgral/` 内的 worktree 会从祖先目录发现它。外部 worktree 见下文。


## 多 Agent 构建约束

- 默认优先局部验证，不要每个 Agent 都完整编译 IntCAD 桌面 App。
- 不允许多个独立 worktree 随意共享可变的 Cargo target 作为正式验证依据。
- 优先复用可信构建环境。只跑 Linux 的重型检查可以用现有 GitHub Actions。
- 三平台构建（`desktop-release.yml`、`desktop-build.yml`）每次触发前都要用户明确批准；
  同一个候选 commit 最多触发其中一个、一次，成功的 run 不重跑。
- 调某个平台的 CI 时先走单平台路径（本地构建或 `diagnostic-package.yml` 这类
  只跑 Linux 的 workflow）；没有单平台路径就先问用户，不要用三平台构建迭代。
- 创建新的大型构建目录前，先检查已有可复用或可安全回收的构建产物。
- 本机原生 Linux 编译/测试不要加 `--target x86_64-unknown-linux-gnu`：加了会在
  target 下另起 `x86_64-unknown-linux-gnu/` 整套重编，体积翻倍。只有交叉编译
  （如 `x86_64-pc-windows-msvc`）才传 `--target`。
- `intgral/.cargo/config.toml` 是本机 Cargo 配置（dev/test 只保留行号级调试信息），
  对 `intgral/` 下所有 worktree 生效；不要在仓库内重复设置或绕开它。
- 不允许为了满足预算而清除其他 Agent 的活跃构建缓存。

## 自动收尾行为

每个 Agent 在完成任务、PR 合并或明确结束工作时，应主动：

1. 确认修改已提交，重要工作已推送。
2. 检查自己创建的 worktree 是否仍有其他任务使用。
3. 检查 tracked、untracked 和 ignored 文件，确认没有唯一副本。
4. 仅对自己已确认可回收的工作区运行 `git worktree remove "$target"`，遇拒绝即停；
   复查注册列表，保留分支，除非用户另行批准删除。
5. 检查对应的独立构建产物是否可以回收。
6. 向总控报告释放的空间和仍然保留的资源。

不确定是否安全时不执行删除。禁止无差别 `rm -rf`，禁止为了腾出空间执行全局
Nix GC 或其他高风险系统清理，禁止修改全局 NixOS/Btrfs 配额或系统配置。

## 仓库外 worktree

OpenCode 从祖先目录发现 `intgral/.opencode/opencode.jsonc`，因此 `intgral/` 下的
各主 checkout 和 `.worktrees/` 下的工作区都自动加载本文件，无需重复配置。

`intgral/` 之外的客户端 worktree 不会自动继承配置。在该 worktree 首次运行一次
幂等 helper：

```sh
/home/hyjing/Code/intgral/.dev/e2e/bin/intcad-e2e-worktree-rules <worktree>
```

它只写该 worktree 的 `.opencode/opencode.jsonc` 加载指针，用绝对 `instructions`
指回本文件，不复制配置或规则。旧版 helper 原样生成的指针可随重跑更新；其他手工
配置需在保留现有内容的前提下更新 `instructions`。

## 入口：Plan / Buil

Spec、重大架构变更、合并、发布仍须用户批准；Build 的自动委派不是额外授权，
也不扩大任务范围。

## 子代理分发

小而明确的任务可以直接完成。独立调查、可并行实现、需要新上下文的审查或 GUI
验收，按需委派给工具当前提供的子代理：只读调查优先 `explore`，实现、审查或
验收可用 `general` 等具备对应能力的子代理。角色由每次任务简报指定，不依赖
项目专用 ID、固定模型绑定或步数。简报写明范围、预期证据与操作边界；
审查和架构评估给只读任务，返回文字结论，不改文件、不再委派。

风险按失败后果、不变量和回滚难度判断：**L1** 局部修改/配置/文案/简单 UI；
**L2** 跨 crate、复杂功能、新模块、多组件状态；**L3** 核心几何/DFM、
Undo/Redo/事务、并发/FFI/生命周期、ACP/MCP/Runtime、权限/认证/更新/发布安全、
核心跨平台架构。按领域读根 `AGENTS.md` 的 "Working on X" 表加载 solidcraft-*
领域技能，再按流程加载 Superpowers 工作流技能（brainstorming、writing-plans、
systematic-debugging、TDD、verification-before-completion 等）。

| 工作 | 模型偏好（能选时） |
|---|---|
| 代码实现，日志检查，脚本运行 | Deepseek最新可用模型最高推理档位，优先使用可用的套餐 |
| GUI/视觉 E2E（只验收）/ 代码审查 / 计划 or 架构设计 | Openai套餐GPT模型/Claude Code套Claude系列模型, 根据任务具体情况自行判断使用的模型和推理强度 |

若工具不能为子代理单独选模型，检查其配置模型或继承的主会话模型和成本；
按任务风险选用当前已授权的合适模型，必要时请用户切换会话模型。模型偏好不阻塞
普通任务，也不放宽成本限制、验收所需能力或独立审查要求。

- 审查遵循既有 Superpowers：每个任务一次 fresh task review（Spec + Quality 同一
  上下文分别结论），完整分支一次强制 final broad review，修复后一次 scoped
  re-review。最终审查步骤始终保留，只按风险选择模型；不得因额度不足把强制审查
  改成自审通过。

- 所有 Reviewer 只审本次 diff、Spec/验收标准与相关调用链；只有具体风险需要时
  才扩展，不默认重扫整个仓库。Astra 不作为常规或并发审查席位；同一问题不并行
  启动多个职责重叠的 GPT reviewer。输入未变且已有通过结论时复用；复用只限
  同一阶段/同一 revision，任务级结论不能替代最终审查，修复后的 scoped re-review
  可复用已有证据。

- 终审只做集成与交付判断，不逐任务复跑已有审查。审查未完成时继续原审查，
  或记录未覆盖范围并报告阻塞。

## 套餐、故障与成本

- 整个工作区禁止官方 DeepSeek API。不得购买额度、上调预算或开启新的付费来源，
  不用推理请求试探余额。

## 原生边界与验证

- 本文件的分发、模型偏好与角色边界是行为指引，不是工具权限或沙箱。
  Plan 仍保留主会话的只读工具权限；委派从 Build 发起。
- 配置修改后 `opencode reload` 验证注册稳定，无需重启服务或改 PTY；目录作用域
  查询使用 URL 中的 `location%5Bdirectory%5D`。
