# IntCAD Work Items（Tickets 面板）UX 审计包：Linux 候选 `eaeaf11`

本包供指定 UX 审计员（Linear INT-1549）对这个候选版本做最终 UX 判断。它只包含工程验收材料：

- 不是 UX 批准；按规格，只有审计员的结论才算 UX 决定。
- 不是发布版本：未签名、未合并，连接 staging 服务。
- 不覆盖 Windows：Windows 验收仍在修复中，另行提供。

包里有三样东西：

- 本文档；
- 可直接运行的 Linux 二进制，在 `bin/`；
- 工程验收时的截图（`screenshots/`）和单方块测试设计（`fixtures/Box.sc`）。

## 1. 候选版本

| 项 | 值 |
|---|---|
| 提交 | `eaeaf11b5a5d9e05627ef4bd8d66edc3b96e5c0d`（分支 `feat/work-items-desktop-actions`，草稿 PR intgral-ai/intcad-client#145，基于 #101） |
| 平台 | Ubuntu 24.04，X11，窗口 1440×900，缩放 1.0 |
| 包类型 | Linux 直接二进制（不是安装包），在 Ubuntu 24.04 构建容器里从干净工作树构建 |
| 二进制 SHA-256 | `4330e61cbbd3c55ce2fa414819da43c4a493a6a1020d3df0aeecf19c89fbbdc7` |
| 构建时间 | 2026-12-11T18:24:34Z |
| 服务端 | staging（登录走 staging AuthKit，需要 staging 账号） |
| 版本号显示 | About 显示 `Version 0.1.4 · commit unknown`。这类构建不写入提交号，请用 SHA-256 核对版本 |

截图来源说明：
- 62 张截图里，15 张（case 10–11）拍自本候选 `eaeaf11`；
- 其余 47 张（准备与 case 1–9）拍自前一个候选 `b591a09`。
- 两者之间的改动主要是 Windows 路径、Git 安全设置，以及“交付到当前窗口打开的分支”（case 10–11）。
- Tickets 面板的其他界面未改，但个别文字可能略有不同。每张截图对应的构建见 `SCREENSHOTS.tsv`。

## 2. 在自己的机器上运行

### 环境要求

- 系统：Ubuntu 24.04 桌面（GNOME 或 XFCE 均可）。
  - Wayland 会话下，应用默认通过 XWayland 运行。
  - Tickets 面板是嵌入的 WebKitGTK 网页，需要 X11 子窗口，`run.sh` 已强制使用 XWayland。
- 软件包：Ubuntu 桌面版通常已自带，缺的话执行：

  ```sh
  sudo apt install git libgtk-3-0t64 libwebkit2gtk-4.1-0 libsoup-3.0-0 libsecret-1-0 gnome-keyring xdg-utils
  ```

- Git：应用在后台调用系统的 `git`，版本至少 2.26；Ubuntu 24.04 自带 2.43。审计员本人不需要使用 Git，只有 case 5 的故障注入需要在终端执行一条命令。
- 账号：一个 staging 账号。未登录时，Work Items 只读。
- 隔离：如果机器上装有正式版 IntCAD，建议在单独的 Linux 用户或虚拟机里审计。这样 staging 的登录信息和最近项目不会与正式版混在一起。

### 校验与启动

```sh
tar xzf intcad-work-items-ux-audit-eaeaf11.tar.gz
cd intcad-work-items-ux-audit-eaeaf11
sha256sum -c SHA256SUMS          # 两行都应显示 OK
ldd bin/solidcraft | grep 'not found' || echo "依赖齐全"
./run.sh --sample                # --sample：启动时打开示例零件 Sample Plate（轨道 A 用）
```

### 登录

1. 点击标题栏右侧的账号区域，选择登录。
2. 浏览器打开设备登录页后，输入窗口里显示的代码，用 staging 账号确认。代码大约 5 分钟过期。
3. 登录信息保存在系统钥匙串（gnome-keyring）里。如果出现 “Unlock Login Keyring”，输入当前用户的登录密码即可。

### 打开 Tickets 面板（必须）

Tickets 默认不在右侧栏里。打开 Preferences（Ctrl+,），在 Layout › Window 勾选 **Show Tickets in the right rail**，点 OK。右侧栏会出现 Tickets 图标。

### 在本机的验收虚拟机里审计

应用已经在 Linux 验收虚拟机（Ubuntu 24.04，XFCE，1440×900）里准备好，通过本机的 VNC 窗口操作：

- **已就绪：** 已登录 staging 测试账号，已打开 Tickets，Sample Plate 已打开（轨道 A 用）。
- **新项目：** 请建在 `/home/intcad/audit/` 下。
- **单方块设计：** 在 `/home/intcad/audit/BoxSource.sc`。
- **旧项目不要用：** `/home/intcad/wi99/` 下的 Bracket 和 Box 是工程验收留下的证据，请勿使用。
- **case 5 的故障注入：** 在虚拟机里打开终端执行（XFCE 底部面板有终端图标）。

### 常见问题

- 首页 Account 区显示 `Intcad accounts are not available in this build.`：这不是构建问题。本构建已内置 staging 登录配置，常见原因有两个：
  - 同一用户下另有一个 IntCAD 进程（包括正式版）正在使用登录信息，同一时间只能有一个进程使用。关闭其他 IntCAD 后重新启动即可。
  - 系统钥匙串未解锁或无法读取。先解锁，再重新启动应用。钥匙串锁着时，应用可能要等解锁对话框处理完才显示窗口。
- Tickets 面板空白：用 `WEBKIT_DISABLE_DMABUF_RENDERER=1 ./run.sh` 启动。部分显卡驱动和虚拟机需要这个设置。
- 关不掉标签页，或窗口像是没反应：多半有对话框被挡在 Tickets/Assistant 面板后面。点右侧栏的 Tickets 图标收起面板，对话框就会露出来。详见第 6 节第 1 条。

## 3. 请审计员重点判断的问题

按规格，以下任一情况都判 FAIL，即使 Git 记录本身正确：
- 目标不明确；
- 错误地显示“已保存”或“已批准”；
- 隐藏了过期的证据。

请特别判断：

1. **找到 T01。** 在窄的停靠面板里，能否快速找到 T01 并打开详情？
2. **认出正在编辑的副本。** 每个窗口顶部都标明正在编辑什么，例如 `Editing branch main (not a Work Item)` 或 `Editing Alice's contribution to T01 · <路径>`。设计师能否据此知道保存会记到哪里？case 3 的保存记在 `main` 上，而不是 T01。这一点是否足够清楚？
3. **预测整合结果。** 在 Bob 冲突时选择 “Keep current file”（Alice 版本），Bob 改的高度会不会保留？正确答案是不会：这是整文件选择。界面能否让人事先预测？
4. **认出交付目标和缺失的检查。** 交付复核界面里，目标分支、来源任务和要交付的文件是否一目了然？复核标题里显示的是任务 UUID 和 `refs/heads/...` 引用，没有显示 T01 和标题。
5. **保存失败。** “Saved, but not recorded” 是否让人明白文件已保存但未记录？失败原因直接显示了原始 Git 命令和英文报错（截图 `c05-67`）。设计师能否理解该怎么办？
6. **过期与作废。** 目标分支变化后，旧的复核和确认是否明显不能再用？提示里是否说明了下一步？
7. **键盘与非颜色区分。** 能否只用键盘完成冲突选择？结果是否有文字标识（例如 `Keep current file`、`Take incoming file`、`Use edited model`、`Unresolved files: 0`），而不只靠颜色？
8. **撤销交付的用词。** 撤销交付时要选 `Parent 1: <提交号>` 作为主线，并勾选 “I have exclusive editing access to this local repository”。设计师能否理解这两项？

## 4. T01 走查步骤

用两个项目：
- **轨道 A**：基于草图的 Bracket，做 case 1–6；
- **轨道 B**：单方块 Box，做 case 7–11。

几何预览、第三方结果、体积检查和交付目前只支持单一基本体设计，所以轨道 B 用 `fixtures/Box.sc`。它是 20×30×40 mm 的单个方块，SHA-256 `b83c917a…290a`。

每个 case 都列出了：操作、期望、工程验收时的观察，以及可对照的截图。

### 准备 A：创建 Bracket 项目

- **操作：**
  1. `./run.sh --sample` 启动并登录，然后打开 Tickets 面板（见第 2 节）。
  2. 保持 Sample Plate 为当前设计，点 **File › New Design**（Ctrl+N）。菜单里没有单独的 “New Project”：Preferences › Design 里的“新建设计时建项目”默认开启，所以 New Design 弹出的是 **New Project** 对话框。
  3. Name 填 `Bracket`；Location 点 Choose… 选 `/home/intcad/audit`；点 Create。Create 会新建项目文件夹，并把**当前打开的设计**（Sample Plate）存进去，成为 `Bracket.sc`。
  4. 查看基线预览，填写身份（姓名、邮箱），然后确认创建基线。
- **期望：** 基线预览列出 `.intcad/` 下的配置文件、设计文件和需求文档；创建后打开 Tickets 面板就能看到这个项目。
- **截图：**
  - 新建项目：`c00-21-new-project-setup.png`
  - 基线预览：`c00-28-baseline-preview.png`
  - 身份：`c00-29-identity-filled.png`
  - 基线已创建：`c00-30-baseline-created.png`
  - 项目的 Tickets 面板：`c00-31-tickets-project.png`

### Case 1 新建并重新打开 T01：PASS

- **操作：**
  1. 在 Tickets 面板点 New Work Item，Kind 选 `Ticket`。
  2. 标题填 `Revise the bracket`，描述填 `Move the mounting hole and add a rib.`，然后点 Create。
  3. 关闭设计标签页，再从 Recent 打开项目；最后重启应用。
- **期望：** 显示 `Work Item definition recorded locally.`；列表出现 T01；关闭、重开、重启后 T01 仍在。
- **观察：** 符合期望。
- **截图：**
  - 新建表单：`c00-32-new-item-form.png`
  - 填好的表单：`c00-33-item-filled.png`
  - 创建后：`c01-34-item-created.png`
  - 列表：`c01-35-item-list.png`
  - 重新打开：`c01-37-reopened-project.png`

### Case 2 评论：PASS

- **操作：** 在 T01 详情里评论 `Please keep the rib under 8 mm.`
- **期望：** 显示 `Recorded locally`，活动记录里出现这条评论，模型文件不变。
- **观察：** 符合期望。
- **截图：** `c02-38-t01-detail.png`、`c02-39-comment-posted.png`

### Case 3 修改模型并保存：PASS

- **操作：**
  1. 打开 Parameters（Change Parameters），把用户参数 `thickness` 从 8 mm 改为 10 mm。
  2. 点 OK，再按 Ctrl+S。
- **期望：** Tickets 状态栏和底部提示都显示 `Recorded locally <提交号>`。
- **观察：** 符合期望。窗口头部为 `Editing branch main (not a Work Item)`，保存记在 `main` 上（见第 3 节第 2 条）。
- **截图：** `c03-44-change-parameters.png`、`c03-47-save-recorded.png`

### Case 4 只选择不修改，以及新增/删除文件：选择 PASS；文件 FAIL（已知）

- **操作：**
  1. 选中实体再取消选择。
  2. 在 Files 面板新建 `notes.txt`，然后删除它（Move to Trash）。
- **期望：**
  - 选择不产生记录；
  - 新增和删除文件都应被记录。
- **观察：**
  - 选择没有产生记录，符合期望。
  - 新增和删除都没有被记录：本版本只记录保存的设计文件，这是已知缺口，会单独跟进。
- **截图：** `c04-48-body-selected.png`、`c04-59-file-added.png`、`c04-62-file-deleted.png`

### Case 5 保存失败与恢复：PASS

- **操作（故障注入是测试准备，不是设计师操作）：**
  1. 在终端执行 `touch <项目文件夹>/.git/index.lock`，模拟 Git 正忙。
  2. 把 thickness 改为 12 mm，按 Ctrl+S。
  3. 执行 `rm <项目文件夹>/.git/index.lock`，然后在 Tickets 点 Refresh，再点 Record now。
  4. 崩溃变体：注入同样的锁，修改并保存，然后立即结束应用（例如 `pkill solidcraft`）。删除锁，重启应用并打开项目，再点 Record now。
- **期望：**
  - 保存后如实显示 “已保存但未记录”；
  - 去掉锁后能在窗口里完成记录；
  - 崩溃重启后仍提示，并能完成记录。
- **观察：**
  - 显示 `Saved, but not recorded: recording failed (…)`，并提供 `Inspect`。后续版本把这个按钮改名为 `Recover`。
  - 去掉锁并刷新后，横幅显示 `Saved changes not recorded … Bracket.sc · Record now`。
  - 点 Record now 后显示 `Recorded locally`。
  - 崩溃重启后出现同样的横幅，Record now 记录的字节与保存时完全一致。
- **注意：** 在两次操作之间不要用其他程序改动设计文件。否则应用会把保存的副本搁置到恢复区，而本候选没有在窗口内处理它的入口（第 6 节第 9 条）。
- **截图：**
  - 失败提示：`c05-67-save-locked.png`
  - Inspect：`c05-70-inspect-locked.png`
  - 刷新后：`c05-72-refreshed-after-lock.png`
  - 记录完成：`c05-73-record-now-done.png`
  - 崩溃后横幅：`c05-86-recovery-banner.png`
  - 崩溃恢复完成：`c05-87-crash-recovered.png`

### Case 6 Alice 与 Bob 的独立副本：PASS

- **操作：**
  1. 在 T01 详情里开始贡献，标签填 `Alice`，文件夹选项目旁的新文件夹（如 `Bracket-Alice`）。
  2. 对 Bob 重复一遍。
  3. 在主窗口的贡献列表里，分别点 `Open in a new window`。
- **期望：** 每个窗口头部写明自己是谁的副本、在哪个文件夹；任何窗口都不会让人“再打开自己这份”。
- **观察：**
  - 头部分别为 `Editing Alice's contribution to T01 · …/Bracket-Alice` 和 `Editing Bob's contribution to T01 · …/Bracket-Bob`。
  - 贡献窗口里 T01 详情为只读，不显示贡献列表。
- **截图：**
  - Alice 已创建：`c06-92-alice-created.png`
  - 贡献列表：`c06-96-contributions-list.png`
  - Alice 窗口：`c06-98-alice-window.png`
  - Alice 窗口的 T01 详情：`c06-99-alice-t01.png`
  - Bob 窗口：`c06-102-bob-window.png`

### 准备 B：创建 Box 项目

- **操作：**
  1. File › Open 打开 `fixtures/Box.sc`。
  2. 在它处于活动状态时，点 File › New Design（弹出 New Project），名称填 `Box`，位置选 `/home/intcad/audit`，然后创建。
  3. 新建 Ticket T01，再新建两个 Goal：G01 和 G02。
- **注意：** 首页的 “Attach project” 显示原始键名，按钮也没有反应（第 6 节第 4 条），请改用 File › New Design。
- **截图：**
  - 首页原始键名：`c00-205-attach-box.png`
  - Box 基线：`c00-224-box-baseline.png`
  - T01 已创建：`c00-241-box-ticket-created.png`
  - Goal 已创建：`c00-251-box-goal-created.png`

### Case 7 整合两份贡献（含三种冲突处理）：PASS

- **操作：**
  1. 为 T01 建 Alice、Bob 两个贡献。
  2. 在 Alice 的窗口里把方块改为 20×25×40（Edit Box），保存；在 Bob 的窗口里改为 20×30×35，保存。
  3. 回到主窗口整合 Alice：没有冲突。
  4. 整合 Bob：`Box.sc` 冲突。依次试 `Keep current file`、`Take incoming file`（用 Tab 移到选项，按 Enter）和 `Edit third result`：
     - Edit third result 会打开单独的编辑器窗口；
     - 把高度改为 45，保存；
     - 用 File › Quit 退出编辑器；直接点窗口的 × 会导致结果不被导入（第 6 节第 7 条）。
  5. 点 `Import saved result`，然后 Prepare，再 Publish。
- **期望：**
  - 每种选择都有文字标识；
  - 预览显示几何；
  - 第三方结果被导入，并发布到 T01。
- **观察：**
  - 冲突的三栏可以预览几何；
  - 结果有文字标识 `Keep current file` / `Take incoming file` / `Use edited model`，以及 `Unresolved files: 0`；
  - 最后显示 `Published to local task`。
- **截图：**
  - 冲突对比：`c07-300-box-compare-bob.png`
  - 几何预览：`c07-301-box-preview.png`
  - Keep current file：`c07-303-box-keep.png`
  - Take incoming file：`c07-307-box-take3.png`
  - 第三方结果编辑器：`c07-314-third-editor.png`
  - 已导入：`c07-331-third-imported.png`
  - 已发布：`c07-333-third-published.png`

### Case 8 目标体积要求与复核：PASS

- **操作：**
  1. 在 G01 里点 Add volume requirement，模型选 `Box.sc`，上限填 30000 mm³。
  2. 点 Review，再点 `Confirm and record goal closure`。
  3. 在 G02 里把上限设为 20000 mm³，再做一次复核。
- **期望：**
  - G01：显示测量值，判定通过，可以记录关闭；
  - G02：判定未通过，不提供关闭。
- **观察：**
  - G01 显示 `Measured pass — not a closure`，测量值 24000，上限 30000；确认后记录了关闭。
  - G02 显示 `Measured miss`，关闭按钮不可用。
  - 测量的是目标自己固定的那个模型版本（20×30×40 = 24000），不是 T01 整合后的结果。请判断界面是否说清了测量的是哪个版本。
- **截图：**
  - 要求表单：`c08-254-box-vol-form.png`
  - 已关联要求：`c08-257-box-requires.png`
  - G01 复核：`c08-258-box-goal-review.png`
  - G01 已关闭：`c08-260-goal-closed.png`
  - G02 复核：`c08-275-fail-review.png`
  - 关闭按钮不可用：`c08-276-fail-review-bottom.png`

### Case 9 复核期间目标被移动：PASS（在 `b591a09` 上验收）

- **操作：**
  1. 打开 T01 → `main` 的 Formal delivery review，点 Freeze delivery candidate，让确认界面保持打开。
  2. 另开一个窗口打开同一项目（提示已打开时选 Open Anyway），修改方块高度并保存，使 `main` 前进。
  3. 回到旧的确认界面，尝试确认。
- **期望：** 旧确认被明确拒绝，并提示先刷新。
- **观察：** 提示 `Close this review and refresh before confirming a new candidate.`；再次打开复核时提示 `a branch changed; refresh before opening a new comparison`。
- **注意：**
  - 截图里红色的 `choose a local delivery branch that is not checked out…` 来自旧版本，本候选已经支持交付到当前打开的分支，不再出现这条提示。
  - case 9 在本候选上没有重跑，请审计员在 `eaeaf11` 上亲自判断。
- **截图：** `c09-341-stale-confirm.png`、`c09-346-review-newmain.png`

### Case 10 交付到当前窗口打开的 `main`：PASS（`eaeaf11`）

- **操作：**
  1. 先改动设计但不保存，然后点 Review delivery。
  2. 撤销这次改动。目标选 `main (open in this window)`。
  3. 冲突选择 `Take incoming file`，点 Freeze delivery candidate，再点 Confirm local delivery。
  4. 交付后在 T01 评论一条。
  5. 打开 Delivery history，再点 View delivered model (read-only)。
- **期望：**
  - 有未保存修改时拒绝交付，并说明原因；
  - 交付后当前窗口的设计自动更新为交付版本；
  - 历史里能看到收据；
  - 交付版本只读打开。
- **观察：**
  - 拒绝文字为 `Save or discard your changes to Box.sc first; this operation updates this window's files`。
  - 目标下方说明 `This branch is open in this window. Confirming updates this window's files to the delivered version.`
  - 交付后设计重新加载为 20×25×45。
  - 历史显示收据，以及 `Original receipt bytes match at this tip`。
  - 交付版本以 `Delivered snapshot (read-only)` 打开。
- **截图：**
  - 未保存时被拒绝：`c10-409-dirty-delivery-refusal.png`
  - 交付复核：`c10-412-delivery-review-eae.png`
  - 已冻结：`c10-414-frozen.png`
  - 已交付：`c10-415-delivered.png`
  - 设计已重新加载：`c10-416-reloaded-box.png`
  - 交付后评论：`c10-419-comment-delivered.png`
  - 交付历史：`c10-421-delivery-history.png`
  - 只读的交付版本：`c10-428-delivered-model-view.png`

### Case 11 撤销交付与单文件恢复：PASS（`eaeaf11`）

- **操作：**
  1. 在 Delivery history 里点 Review delivery undo。选择 `Parent 1: <提交号>` 作为主线，勾选 `I have exclusive editing access to this local repository`，然后确认。
  2. 点 Review one-file restore。版本选交付提交，路径选 `Box.sc`，查看预览后确认。
- **期望：**
  - 撤销后设计回到交付前的版本；
  - 单文件恢复只改动这一个文件，设计回到交付版本。
- **观察：**
  - 撤销后设计重新加载为交付前的尺寸，历史显示 `Verified undo active`。
  - 恢复的预览只列出 `Box.sc`，确认后设计重新加载为 20×25×45。
- **截图：**
  - 撤销复核：`c11-431-undo-review.png`
  - 选中 Parent 1：`c11-436-parent1-selected.png`
  - 已撤销：`c11-437-undone.png`
  - 单文件恢复：`c11-444-one-file-restore.png`
  - 恢复预览：`c11-447-restore-preview.png`
  - 已恢复：`c11-449-restored.png`
  - 恢复后的几何：`c11-450-restored-geometry.png`

## 5. 工程验收矩阵（Linux，真实窗口）

| Case | 结论 | 构建 |
|---|---|---|
| 1 新建/重开 T01 | PASS | b591a09 |
| 2 评论 | PASS | b591a09 |
| 3 修改并 Ctrl+S | PASS | b591a09 |
| 4 只选择 | PASS | b591a09 |
| 4 Files 面板新增/删除文件 | **FAIL**（已知缺口，单独跟进） | b591a09 |
| 5 保存失败与恢复 | PASS | b591a09 |
| 6 Alice/Bob 副本与窗口 | PASS | b591a09 |
| 7 整合与三种冲突处理 | PASS | b591a09 |
| 8 目标体积要求 | PASS | b591a09 |
| 9 复核期间目标移动 | PASS | b591a09（未在 eaeaf11 重跑） |
| 10 交付到当前打开的 `main` | PASS | eaeaf11 |
| 11 撤销交付与单文件恢复 | PASS | eaeaf11 |
| 14 旧数据迁移 | NOT_RUN（没有旧项目样本） | — |
| T14 质量上限 | NOT_RUN（依赖的 BM-5 尚未接入） | — |
| 交付中途崩溃的恢复 | NOT_RUN | — |

除第 4 条的 Files 面板缺口外，以上 case 都在真实窗口里完成，没有使用 Git 命令行；Git 只用于读取证据和 case 5 的故障注入。这是工程验收，不是 UX 结论。

## 6. 已知问题与限制（本候选）

以下问题已知；严重程度请审计员判断：

1. **对话框可能被面板挡住。**
   - Tickets 和 Assistant 面板是叠在应用上的原生网页窗口，应用自己的对话框可能被压在下面。例如关闭有未保存修改的标签页时，“Save changes to …?” 被挡住，看起来像关不掉。
   - Windows 上已确认；Linux 上是同样的叠放机制。
   - 临时办法：收起 Tickets 面板。
   - 后续本地版本已修复，尚未进入本候选。
2. **Files 面板新增/删除文件不会被记录**（case 4）。
3. **只支持单一基本体设计。** 几何预览、第三方结果、体积检查和交付都只支持单一基本体设计；应用里也没有新建基本体方块的命令，所以提供了 `fixtures/Box.sc`。
4. **首页 “Attach project” 不可用。** 它显示原始键名 `project.attach.*`，按钮也没有反应。请用 File › New Design（它弹出 New Project）。
5. **账号菜单显示原始账号 ID。** 显示的是 `acct_…`；标题栏还有红色的 `Credits unknown`（staging 环境）。
6. **保存失败的原因是原始 Git 输出**（`c05-67`）。
7. **第三方结果编辑器必须用 File › Quit 退出。** 直接关窗口会显示 `Editor exited unsuccessfully. No result was imported`。
8. **贡献窗口偶尔打不开。** 有一次 `Open in a new window` 没有打开新窗口，也没有任何提示，重试或作为标签页打开即可。
9. **恢复区的副本无法在窗口内处理。**
   - 记录失败后，如果设计文件又被应用以外的程序改动，保存的副本会被搁置到恢复区，本候选没有在窗口内处理它的入口。
   - 后续本地版本已经加入 “Restore this saved version / Keep the current file”，目前仍在审查。
10. **交付复核里文件选项的鼠标点击。** 测试虚拟机里鼠标点击这些选项没有反应，键盘 Tab/Enter 可以。这可能只是虚拟机输入的问题，请在真机上用鼠标试一下。
11. **所有记录都只在本地。** 推送和远程界面不在本版范围内。
12. **“新建项目”藏在 New Design 后面。** File 菜单里没有 New Project；New Design 在默认设置下弹出 New Project，并把当前打开的设计存进项目，而不是新建空白设计。Tickets 的空状态 “Open a project folder to use Work Items.” 也没有指向这里。
13. **Assistant 改模型时的记录方式（未实测，待验证）。** Assistant 能改模型，也能读 Work Item（`work_item.list`/`inspect`），但不能新建、评论或开始贡献（写入锁定）。它的保存经您批准后走控制通道直接执行，绕过了 Ctrl+S 的记录流程（`control.rs:1878` 对比 `save_job.rs:152`）：文件写到磁盘，但不会立即提交。理论上之后会出现 “Saved changes not recorded … Record now”，可能要先点 Refresh。验证方法：在贡献窗口让 Assistant 按 T01 改模型并保存，看 Assistant 怎么说、Tickets 面板显示什么。若 Assistant 说已保存而窗口没有“未记录”提示，按规格判 FAIL（错误地显示已保存）。
14. **四种 Kind 的新建表单完全一样。** Goal、Ticket、Requirement、Decision 都只有标题和描述；Kind 只决定编号前缀（G/T/R/D）和列表里的标签。新建之后也只有 Goal 多出 “Add volume requirement”、复核和关闭；Ticket、Requirement、Decision 的后续操作相同。规格要求每种 Kind 有自己的字段和关联（规格第 33、93、161 行）：Requirement 要有来源、引用的约束、单位和比较方式；Decision 要关联有冲突的需求，并记录备选方案和人的选择。本候选都没有实现，实现计划里也没有把它排除，工程验收 case 1–11 也没覆盖。目前带结构的 Requirement 只能通过 Goal 的 “Add volume requirement” 创建。

## 7. 记录模板与回传方式

每个 case 一行。截图或录屏请用文件名引用：

| Case/步骤 | 期望 | 实际观察 | 截图/录屏 | 结论（PASS/FAIL/BLOCKED/NOT_RUN） | 备注（误解的标签或操作、建议） |
|---|---|---|---|---|---|
| 1 新建 T01 | | | | | |

请把填好的表格和截图交回给实现负责人：
- 需要修的问题会登记到 intcad-client #99，或拆成单独的 issue；
- UX 结论记录在 Linear INT-1549；
- 原始证据只留在本地，不放进 Wiki。

修复后的候选会重跑受影响的步骤。

## 附：包内文件

| 路径 | 内容 |
|---|---|
| `README.md` | 本文档 |
| `run.sh` | 启动脚本（强制使用 XWayland；参数原样传给应用） |
| `bin/solidcraft` | 候选二进制 |
| `fixtures/Box.sc` | 单方块测试设计（20×30×40 mm） |
| `screenshots/` | 62 张工程验收截图，文件名前缀为 case 编号 |
| `SCREENSHOTS.tsv` | 每张截图对应的构建和运行目录 |
| `SHA256SUMS` | `bin/solidcraft` 与 `fixtures/Box.sc` 的校验和 |
