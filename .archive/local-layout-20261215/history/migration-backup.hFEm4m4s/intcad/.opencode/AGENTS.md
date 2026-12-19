# IntCAD 本机 OpenCode 规则（仅本机，不提交）

本文件只对当前机器上的 OpenCode 会话生效。它不是团队公共规范，不进入 Git，
不推送到 PR，也不影响其他开发者。公共跨平台规则仍以仓库根目录的 `AGENTS.md`
为准。

## IntCAD 桌面 E2E（本机）

只在任务需要 IntCAD 桌面/GUI 可用性、面板交互或截图验收时使用；普通代码编辑、
单测和无需 GUI 的工作照常执行。

- 入口固定为主 checkout 的 `/home/hyjing/Code/intgral/intcad/.dev/e2e/bin/intcad-e2e`；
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
- 规则加载：主 checkout 的 `.opencode/opencode.jsonc` 用绝对 `instructions`
  指向本文件；主目录内的 worktree 会从祖先目录发现它。仓库外 worktree 见下一节。

## 磁盘预算：500 GiB

所有 IntCAD 工作区及其构建产物的合计磁盘占用目标不得超过 **500 GiB**。

统计范围：

- IntCAD 主仓库，包括 `.git`。
- 当前所有 IntCAD Git worktree，包括仓库目录外的 worktree。
- 主工作区与各 worktree 的 Cargo target。
- `.shared-target`、`.targets` 等历史或新建的构建目录。
- IntCAD 的本地测试输出、打包产物和其他大型生成文件。

排除：

- Nix Store。
- 用户全局 Cargo registry、Git 缓存。
- 其他项目和无关系统文件。

统计时避免重复计算嵌套目录。主仓库的 `du` 已包含其内部 worktree；只额外加上
仓库目录之外的 worktree。Btrfs reflink、硬链接和压缩会让 `du` 与 `df` 的口径
不同，因此同时关注实际文件系统剩余空间：

```sh
du -sx --block-size=1 /home/hyjing/Code/intgral/intcad
git worktree list --porcelain
df -B1 /home/hyjing/Code/intgral/intcad
```

### 行为阈值

| 合计占用 | 行为 |
|---|---|
| 小于 400 GiB | 正常开发。 |
| 400–450 GiB | 警告：检查无用 worktree、闲置 target 和遗留打包输出。 |
| 450–500 GiB | 禁止启动新的重量级本地编译，优先使用 CI。 |
| 达到或超过 500 GiB | 暂停会显著增加磁盘占用的操作，先安全回收资源。 |

另外，本机文件系统剩余空间低于 **150 GiB** 时，同样不得启动新的重量级编译，
即使项目总占用尚未达到 500 GiB。

重量级编译指完整桌面 App 编译、全 workspace release 构建、完整打包矩阵，以及
其他预计增加数 GiB 的命令。局部单元测试、格式检查和只读磁盘统计不受限制。

## 多 Agent 构建约束

- 默认优先局部验证，不要每个 Agent 都完整编译 IntCAD 桌面 App。
- 本机允许并行运行重量级本地构建，不设数量上限；启动前仍须检查磁盘占用和
  文件系统剩余空间，遵守上面的磁盘阈值。
- 不允许多个独立 worktree 随意共享可变的 Cargo target 作为正式验证依据。
- 优先复用可信构建环境；完整回归和打包优先使用现有 GitHub Actions。
- 创建新的大型构建目录前，先检查已有可复用或可安全回收的构建产物。
- 不允许为了满足预算而清除其他 Agent 的活跃构建缓存。

## 自动收尾行为

每个 Agent 在完成任务、PR 合并或明确结束工作时，应主动：

1. 确认修改已提交，重要工作已推送。
2. 检查自己创建的 worktree 是否仍有其他任务使用。
3. 检查 tracked、untracked 和 ignored 文件，确认没有唯一副本。
4. 安全移除确定不再需要的工作区。
5. 检查对应的独立构建产物是否可以回收。
6. 向总控报告释放的空间和仍然保留的资源。

不确定是否安全时不执行删除。禁止无差别 `rm -rf`，禁止为了腾出空间执行全局
Nix GC 或其他高风险系统清理，禁止修改全局 NixOS/Btrfs 配额或系统配置。

## 仓库外 worktree

本机日常 worktree 都在主仓库目录内。OpenCode 从祖先目录发现主工作区的
`.opencode/opencode.jsonc`，因此主目录内的现有和新建 worktree 都自动加载本文件，
不需要在 worktree 里复制规则或每次粘贴提示词。

如果以后把 worktree 放到主仓库目录之外，祖先发现到不了这里。在该 worktree 首次
运行一次幂等 helper：

```sh
/home/hyjing/Code/intgral/intcad/.dev/e2e/bin/intcad-e2e-worktree-rules <worktree>
```

它只写该 worktree 的 `.opencode/opencode.jsonc`，用绝对 `instructions` 指回本文件，
并确认该文件被本地 Git 排除；重复运行不会重复写入。之后照常启动 OpenCode 即可。
helper 不复制本文件，规则仍只有主 checkout 这一份。

## 测量记录

初次启用本规则时测得 IntCAD 总占用约 **202.4 GiB**，已达到当时的 200 GiB 暂停阈值；
随后其他 Agent 回收了 `.shared-target` 等闲置资源，再次测得约 **150.2 GiB**，
文件系统剩余约 741 GiB。两次测量之间本任务只清理了自己 worktree 的 1.1 GiB
Cargo target，未删除其他 Agent 的工作区或缓存。该数字只是快照，执行上面的统计
命令获取当前值。

预算上调到 500 GiB 时（2026-11-19）测得约 **177.5 GiB**（含 `.git`），
文件系统剩余约 570 GiB；此时 500 GiB 项目预算加 150 GiB 剩余空间下限合计
650 GiB，会超过现有剩余空间，因此 150 GiB 文件系统下限仍是实际先触发的约束。

## 入口：Plan / Build

日常入口：

| 入口 | 模型 | 用途 |
|---|---|---|
| `build` | OpenDesign DeepSeek V4.1 Flash Eco High | 执行总控：接收已批准 Spec，推进 Code → CI → E2E → Review → Delivery |
| `plan` | 不固定，跟随会话模型；用户自行选择模型与推理等级 | PRD、架构、Spec、技术讨论；只读，不实施 |

### 切换语义（原生限制）

- 切换 Agent **不会**改写会话已保存的模型：在 Plan 选了 Sol High 再切到 Build，
  会话仍是 Sol High。切到 Build 时同时把模型设为 DeepSeek，或新建会话。
- 只改配置文件中的 `default_agent`/`model` 只影响新会话；已有会话保留显式选择，
  `/reload` 不强行改写。
- 以实际 assistant turn 的 agent/model 为运行证据，不看空会话顶层字段。

### 用户保留的决定权

Spec、重大架构变更、合并、发布仍须用户批准；Build 的自动委派不是额外授权，
也不扩大任务范围。

## 子代理分发（软规则）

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
| 常规实现、CI/日志、E2E 脚本、任务审查和 L1 终审 | OpenDesign DeepSeek Eco High |
| GUI/视觉 E2E（只验收） | Terra High，优先具备视觉与 VM 工具的执行者 |
| 代码审查、复杂架构问题、多模态任务 | **GPT-6.2 Sol High**（`openai/gpt-6.2-sol#high`）——用户 2026-11-24 指定 |
| 详细 Spec、复杂跨模块设计、疑难 Bug | Sol High，优先由用户在 Plan 中选择 |
| L2/L3 集成与终审 | Sol High（审查部分用 GPT-6.2 Sol High） |
| L3 重大架构、不变量或安全风险加审 | Astra High |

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

- 使用 DeepSeek 时只用 OpenDesign 订阅的 Eco 模型；官方 API 不授权。
  不得购买额度、上调预算或开启新的付费来源，不用推理请求试探余额。
- Eco 限流或不可用时，先核实原 Worker 状态，在 ledger 记录 worktree、branch、
  HEAD/dirty、完成步骤、测试与副作用，然后报告 BLOCKED。不切换来源，不并行重放。

## 原生边界与验证

- 本文件的分发、模型偏好与角色边界是行为指引，不是工具权限或沙箱。
  Plan 仍保留主会话的只读工具权限；委派从 Build 发起。
- 配置修改后 `opencode reload` 验证注册稳定，无需重启服务或改 PTY；目录作用域
  查询使用 URL 中的 `location%5Bdirectory%5D`。
