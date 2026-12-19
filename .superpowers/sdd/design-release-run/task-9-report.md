# Task 9 报告：AppImage `.zsync` 与 `.upd_info` 读取器

## 基线与提交

- 工作区：`/home/hyjing/Code/intgral/.worktrees/client-204-t9-zsync`
- 分支：`release/appimage-zsync`
- 基线：`18a54976b98b387782ceea5d09311d14c40a20af`（PR #283 / T8 终审修复头，packaging 仍 disabled）
- 本地具名提交（仅本地；未委派、未推送、未建 PR、未运行云端、未读取 secret、未启用打包、未发布、未修改 release 文本）：
  - `fb988da0d06802920a954f2360a4bb99b711dc7b` — `Add AppImage upd_info reader and pinned zsync generation`
  - `d39eb437dda927cddb02af06d628c31ba62c27d7` — `Wire AppImage zsync artifact into linux_appimage`
  - `78665a4262c124353bb5e52b2fb598e49048e14b` — `Harden AppImage zsync checks and real fixture opt-in`（第 1 轮修复，见文末）
- 工作树：clean。

## API

### `.upd_info` 读取器（`linux_appimage_producer.py`）

- `MAX_UPDATE_INFO_BYTES = 1024`（与 AppImage runtime 固定槽位和 R1 实测一致）。
- `read_update_info(raw) -> str`：
  - 只解析传入的 read-back AppImage 字节，不执行、不写文件；
  - 复用 `linux_build_payload._require_elf_x86_64_executable(raw, "AppImage")` 的 ELF64 little-endian、x86_64、可执行结构、程序头与入口校验，错误转换为 `Refused`；
  - 解析 ELF64 节头表（`e_shentsize == 64`、`e_shnum > 0`、`e_shstrndx != SHN_XINDEX`、表范围严格在文件内、`e_shoff >= 64`），校验 `.shstrtab` 为 `SHT_STRTAB`、大小 ≤ 1 MiB 且不越界；逐节读取名称，任何越界/未终止节名拒绝；
  - `.upd_info` 必须恰好出现一次且 `sh_type == SHT_PROGBITS (1)`；缺失、重复或 NOBITS/NULL/SHT_STRTAB 等错误类型拒绝；
  - 节偏移/长度越过文件结尾、内容短于 `UPDATE_INFO + NUL` 均按 truncated 拒绝；节长度 > 1024 按 oversized 拒绝；
  - 内容必须等于 `UPDATE_INFO` 且其后全部为 NUL（至少一个 NUL 终止符）；返回 `UPDATE_INFO`。

### `.zsync` 解析器与生成器（新模块 `linux_appimage_zsync.py`）

- `verify_zsync(raw, *, name, length, sha1, epoch) -> dict`：
  - `raw` 必须是 `bytes`；`length > 0`、`epoch` 为严格 `int`、`sha1` 为 40 位小写 hex；错误类别含 `expected`；
  - 头部以首个空行结束，总头部（含空行）≤ 4096 字节，否则拒绝；ASCII 可打印行，逐行 `Key: value`；重复 key、未知 key、缺失 key、键序错乱均拒绝；
  - 恰好要求固定键序 `zsync, Filename, MTime, Blocksize, Length, Hash-Lengths, URL, SHA-1`（与锁定 zsyncmake 0.6.2 实际输出一致），返回 `name/length/sha1/epoch/blocksize/hash_lengths/blocks/payload_bytes`。
- `release_name(version)`：`intcad-<version>-linux-x86_64.AppImage`。
- `extract_readback(archive_path, *, name, digest, size, directory)`：在 read-back 时对上传 ZIP 再次调用 `check_zip_members`，把唯一已验证成员流式写为私有目录 0700 下的 `<name>`（0600），边写边校验长度与 SHA-256；任何失败清理本次新建目录，不覆盖既有目录。
- `produce(*, source, output, version, epoch, lock, opener=None, image=None, zstd=None) -> Path`：
  - 校验 read-back 文件为 absolute、regular single-link、大小有界；读取到内存后先执行 `appimage.read_update_info(raw)`，再准备工具；
  - 临时私有工作目录（`TemporaryDirectory(dir=output.parent)`，0700）内：`_prepare_tool` 调用 `package_tools.fetch_tool(lock, "zsyncmake", fetch_work, opener, ...)`，用 `package_tools.tool_executable` 定位，再经 `linux_format_readback.copy_pinned_tool` 以 lock 的 `executable_sha256` 做可执行摘要校验并复制成私有副本（`0o500`）；
  - 把 read-back 字节写到工作目录下发布文件名 `<name>`，设置 `mtime = epoch`；
  - `_run_zsyncmake` 以最小环境 `{"HOME": <work>, "LC_ALL": "C", "TZ": "UTC", "PATH": "/usr/bin:/bin"}`、`cwd=<work>` 执行 `zsyncmake -u <name> -o <name>.zsync <name>`（umask 022、无 stdin/stdout/stderr、timeout 180）；失败转为 `Refused("AppImage zsyncmake failed")`；
  - 读回输出（私有 regular single-link，大小 ≤ 16 MiB）后执行 `verify_zsync`，以原子 `_publish` 发布唯一成员 `<name>.zsync`（0600），返回其路径；
  - 全程不读取、不传递 GitHub token 或任何凭据给子进程。
- `linux_deb_workflow.py` 新 API：
  - `APPIMAGE_READBACK_DIR = "appimage-readback"`；
  - `readback(..., "appimage")` 将上传 ZIP 验证并落盘到 `<RUNNER_TEMP>/intcad-linux-tarball/appimage-readback/<name>`，输出仍为 `verified=true`；
  - `zsync(environ)`：校验 policy enabled、当前 protected context、环境严格正整数 epoch（≤ `MAX_EPOCH=253402300799`），重验 read-back 文件大小/SHA-256 等于 `APPIMAGE_PACKAGE_NAME/SHA256/BYTES`，加载 tool lock，调用 `appimage_zsync.produce`，写步输出 `package/name/sha256/bytes`；
  - CLI 新增 `zsync --format appimage`（其他 format 拒绝），所有拒绝仅打印固定类别 `Linux package refused.`。

## `.zsync` 字段规则

| 字段 | 严格要求 |
|---|---|
| `zsync` | 必须为 `0.6.2`（锁定 `zsyncmake 0.6.2-3ubuntu1`） |
| `Filename` | 等于发布文件名 `intcad-<version>-linux-x86_64.AppImage` |
| `MTime` | 等于 `SOURCE_DATE_EPOCH` 的 RFC 2822 UTC，固定英文星期/月、`DD` 两位、`+0000` |
| `Blocksize` | 严格十进制正整数（无前导零/符号），必须为 2 的幂且 `1024 <= Blocksize <= 1048576` |
| `Length` | 严格十进制整数，必须等于 read-back AppImage 字节数 |
| `Hash-Lengths` | 严格三段十进制 `seq,weak,strong`；`seq ∈ {1,2}`、`1<=weak<=4`、`3<=strong<=16` |
| `URL` | 等于发布文件名（`zsyncmake -u <name>`） |
| `SHA-1` | 40 位小写 hex，必须等于 read-back AppImage 的 SHA-1 |
| 头部/正文边界 | 头部含终止空行 ≤ 4096 字节；`blocks = ceil(Length / Blocksize)`；`payload_bytes = blocks * (weak + strong)` ≤ 16 MiB；文件总长度必须精确等于 `header_bytes + payload_bytes`（截断/多余字节均拒绝） |

## 工作流改动（`.github/workflows/desktop-build.yml` `linux_appimage`）

- 保留原 `needs`、`if` 门禁、权限、所有原有输出（`verified`、`artifact_id`、`archive_sha256`、`package_sha256`、`package_bytes`、`binding_sha256`）；无 `environment`、无 `secrets`，pins 仍只出现在既有 authorize env/if，绝不进入 `run:`。
- 在 `readback` 之后新增两步：
  1. `Make and verify the AppImage .zsync`（`id: zsync`，`if: steps.readback.outputs.verified == 'true'`）：env 只有 policy、`APPIMAGE_PACKAGE_NAME/SHA256/BYTES`（来自 `steps.stage.outputs`）和 `APPIMAGE_SOURCE_DATE_EPOCH: ${{ needs.release_admission.outputs.source_date_epoch }}`；无 `github.token`、无 GH token/path；run 只有 `linux_deb_workflow.py zsync --format appimage`。
  2. `Upload only the private AppImage .zsync`（`id: zsync_upload`）：固定 `actions/upload-artifact@ea165f8d65b6e75b540449e92b4886f43607fa02`，artifact 名 `intcad-linux-appimage-zsync`，path 为 `${{ steps.zsync.outputs.package }}`（单文件单成员），`retention-days: 90`、`compression-level: 0`、`if-no-files-found: error`。
- 新增作业输出供 T10：
  - `zsync_artifact_id: ${{ steps.zsync_upload.outputs.artifact-id }}`
  - `zsync_archive_sha256: ${{ format('sha256:{0}', steps.zsync_upload.outputs.artifact-digest) }}`
  - `zsync_sha256: ${{ steps.zsync.outputs.sha256 }}`
- token 仍只在既有下载步骤 `acquire` 与 `readback`（job 文本各出现 2 次）；新增两步均无 token。

## 真实文件与工具证据（第 1 轮更正）

- 真实 R1 时期 AppImage 由可选环境变量 `INTCAD_REAL_APPIMAGE` 指定（本地只读挂载到容器 `/r1`，不进入仓库，也不硬编码本机路径），可用 `INTCAD_REAL_APPIMAGE_SHA256` 核对期望 SHA-256。
  - R1 文件：大小 210,557,432 字节，SHA-256 `0ff146453981ecb5a8f143e7822fe41881effd4457a0ed291c04dc3e83f13044`；
  - 只读打开并解析，未执行、未复制进仓库、未提交；
  - `.upd_info` 为 `SHT_PROGBITS`，位于偏移 932112、大小 1024，内容为 `UPDATE_INFO` + NUL 填充，读取器返回 `UPDATE_INFO`；
  - 同一真实文件的 `name/length/sha1` 配合 `Blocksize: 4096`、`Hash-Lengths: 2,2,5`（51406 块、359842 字节 payload）构造的合法 `.zsync` 被解析器正例接受。
- 锁定 `zsyncmake`：lock 记录 `zsync_0.6.2-3ubuntu1_amd64.deb`（SHA-256 `abe0e8d4…f5178`），解出可执行 `usr/bin/zsyncmake` SHA-256 `555d009c…df665`（92408 字节），通过只读挂载 `/pinned` 与 `INTCAD_PINNED_TOOLS=/pinned` 使用，未提交。
- **更正之前的表述**：
  - `test_linux_real_tools.RealToolTests.test_zsync_through_the_pinned_zsyncmake_is_deterministic` 是在**合成 AppImage 字节**上运行锁定 `zsyncmake` 两次验证确定性，并非 R1 文件本身；
  - 之前的 `RealAppImageReadTests` 硬编码了本机绝对路径，且同路径挂载在 rootless Docker 下不可见而被跳过；旧报告“挂载 R1 后通过”的表述不准确，已由第 1 轮的可选环境变量测试取代。
  - 第 1 轮新增 `RealAppImageEndToEndTests.test_real_appimage_produces_identical_verified_zsync_twice`：同时设置 `INTCAD_REAL_APPIMAGE` 与 `INTCAD_PINNED_TOOLS` 时，对真实 R1 文件读取 `.upd_info`，用生产 `produce` 跑两次锁定 `zsyncmake`，结果 360,082 字节完全一致，`verify_zsync` 核对 Length/SHA-1/MTime/块数通过（51,406 块、Blocksize 4096、Hash-Lengths 2,2,5、payload 359,842 字节；测试 epoch 1700000000 对应 `Tue, 14 Nov 2023 22:13:20 +0000`）；独立控制器使用 epoch 1796951560 也得到同样 360,082 字节且 `MTime: Fri, 11 Dec 2026 01:12:40 +0000`。
  - 任一可选环境变量未设置或对应文件缺失时，新真实测试以明确原因跳过；`INTCAD_REQUIRE_REAL_TOOLS=1` 只对实际锁定工具测试（经 `real_tools.missing()`）严格失败，不对可选历史 AppImage fixture 失败。

## 红（测试先行）命令与结果

日志均在 `/tmp/opencode/`：

- `.upd_info` 测试（实现前）：
  `docker run --rm --network none --user 1000:1000 -e HOME=/tmp --tmpfs /tmp:rw,exec,nosuid,size=2g -v "$PWD:/work:ro" -w /work intcad-t1-jammy-venv:local python3 -B -m unittest discover -s .github/release-drafts -p 'test_linux_appimage_producer.py' -v`
  FAIL — `Ran 5 tests`, `errors=3`（缺少 `linux_appimage_producer.MAX_UPDATE_INFO_BYTES`）；日志 `/tmp/opencode/t9-red-producer.log`
- `.zsync` 测试（实现前）：
  同上，`-p 'test_linux_appimage_zsync.py' -v`
  FAIL — `Ran 1 test`, `errors=1`（`ModuleNotFoundError: No module named 'linux_appimage_zsync'`）；日志 `/tmp/opencode/t9-red-zsync.log`
- 其余 readback/工作流静态/真实工具测试与实现/接线同批写入，在实现后的聚焦与完整套件中验证（见下）；未保留单独的红日志。

## 绿（聚焦与完整套件）命令与结果

容器统一参数：`--network none --user 1000:1000 -e HOME=/tmp --tmpfs /tmp:rw,exec,nosuid,size=2g`，挂载 `-v "$PWD:/work:ro" -w /work`，宿主清理 `RUSTC_WRAPPER`、`RUSTC_WORKSPACE_WRAPPER`、全部 `SCCACHE_*`。

- 聚焦：
  - `test_linux_appimage_producer.py`：PASS — `Ran 5 tests`, `OK`；日志 `/tmp/opencode/t9-green-producer.log`
  - `test_linux_appimage_zsync.py`（第 1 轮前无环境变量运行）：PASS — `Ran 10 tests`, `OK (skipped=1)`；日志 `/tmp/opencode/t9-green-zsync2.log`（旧同路径挂载记录 `/tmp/opencode/t9-real-appimage.log` 已由第 1 轮环境变量测试取代，见下）
  - `test_linux_deb_producer.py`：PASS — `Ran 6 tests`, `OK`；日志 `/tmp/opencode/t9-green-deb3.log`
  - `test_linux_real_tools.py -k zsync`（挂载锁定 zsyncmake，`INTCAD_PINNED_TOOLS=/pinned`）：PASS — `Ran 1 test`, `OK`；日志 `/tmp/opencode/t9-real-zsync.log`
  - `test_linux_tarball_workflow.py -k appimage`：PASS — `Ran 2 tests`, `OK`；日志 `/tmp/opencode/t9-green-wf.log`
- Jammy release-drafts 全套（挂载只读 R1 AppImage 与 `/tmp/opencode/pinned-tools` 为 `/pinned`，`INTCAD_PINNED_TOOLS=/pinned`）：
  `python3 -B -m unittest discover -s .github/release-drafts -p 'test_*.py'`
  PASS — `Ran 925 tests`, `OK (skipped=14)`；日志 `/tmp/opencode/t9-jammy-release.log`
- Jammy scripts 全套（哈希锁定 SDK，`--network none` 下离线安装 wheels 并设 `INTCAD_REQUIRE_PINNED_SDK=1`）：
  `python3 -m venv /tmp/sdk && /tmp/sdk/bin/pip install --no-index --require-hashes --find-links /wheels -r .github/scripts/cache-copy-requirements.txt && INTCAD_REQUIRE_PINNED_SDK=1 exec /tmp/sdk/bin/python3 -B -m unittest discover -s .github/scripts -p 'test_*.py'`
  PASS — `Ran 603 tests`, `OK (skipped=4)`；日志 `/tmp/opencode/t9-jammy-scripts.log`
- protected caller lint（清理 `RUSTC_WRAPPER` / `RUSTC_WORKSPACE_WRAPPER` / 全部 `SCCACHE_*`）：
  `SHELLCHECK=/nix/store/bspf6ka6ck7dlfy00vgpgdkr81sbmi2m-shellcheck-0.11.0-bin/bin/shellcheck python3 -B .github/scripts/check-protected-caller-lint.py`
  PASS — exit 0，`Ran 37 tests`, `OK`，仅接受已知 actionlint 1.7.12 `concurrency.queue` 诊断；日志 `/tmp/opencode/t9-lint.log`
- `git diff --check`：PASS — exit 0。

## 测试数变化

- release-drafts：908 → 925（+17：`test_linux_appimage_producer` +3、新增 `test_linux_appimage_zsync` 10、`test_linux_deb_producer` +2、`test_linux_real_tools` +1、`test_linux_tarball_workflow` +1）；skipped 14（挂载真实文件/工具后）。
- scripts：603 → 603（无变化）；skipped 4。

## 局限

- 仅在本地离线 Jammy 容器验证；hosted `upload-artifact`、真实 `linux_appimage` 作业运行、T10 `release_stage` 消费和发布路径未执行（NOT_RUN）。
- 本地容器没有 `/usr/bin/zstd` 与网络，真实 `zsyncmake` 测试用已核对 lock 摘要的本地可执行字节，通过替换 `fetch_tool` 提供到生产 `produce` 路径；`fetch_tool` 的 deb+zstd 解包路径未在本容器重跑（既有 `test_package_tools.py` 覆盖），实际 GitHub Jammy runner 依赖 lock 固定的宿主 zstd。
- 本地容器未挂载真实 R1 AppImage 或锁定工具时，两项真实测试会以原因跳过；提交中不含任何真实 AppImage 或工具二进制。
- `.upd_info` 槽位上限固定 1024 字节，与锁定 AppImage runtime/R1 文件一致；解析器严格校验 `.zsync` 头部和按公式的校验块字节长度，不重新计算 zsync 客户端逐块滚动校验算法（客户端消费不在 T9 范围）。
- 未运行真实 AppImage（按要求只读解析，不执行）；未推送、未开 PR、未触发云端构建/发布，packaging 仍保持 disabled。


---

# 第 1 轮修复（基线 d39eb437dda927cddb02af06d628c31ba62c27d7）

## 提交

- `78665a4262c124353bb5e52b2fb598e49048e14b` — `Harden AppImage zsync checks and real fixture opt-in`
- 仅本地提交；未委派、未推送、未云端、未读取 secret、未启用打包或发布；工作树 clean。

## 修复内容

1. **`.upd_info` 节类型（P2）**：`linux_appimage_producer.read_update_info` 增加 `row[1] == SHT_PROGBITS (1)` 校验，拒绝 `SHT_NOBITS (8)`、`SHT_NULL (0)`、`SHT_STRTAB (3)` 等错误类型；1024 字节上限保留（R1 `.upd_info` 为 PROGBITS、偏移 932112、长度 1024，与锁定 type2-runtime 20251108 一致）。新增测试 `test_update_info_reader_requires_a_progbits_section`。
2. **去除本机绝对路径与严格工具模式分离（P2）**：
   - 删除 `test_linux_appimage_zsync.py` 中所有硬编码本机路径；真实 AppImage 改由可选 `INTCAD_REAL_APPIMAGE` 指定，可选 `INTCAD_REAL_APPIMAGE_SHA256` 核对文件摘要；
   - 未设置/文件缺失时直接 `unittest.SkipTest` 并给出明确原因，不再调用 `real_tools.missing()`；`INTCAD_REQUIRE_REAL_TOOLS=1` 只要求实际锁定工具（`test_linux_real_tools` 的 `pinned()` 经 `real_tools.missing()`），不因可选历史 fixture 缺失失败；
   - `test_real_tools.OTHER_SKIPS` 增加 `test_linux_appimage_zsync.py` 可选环境变量跳过原因前缀，满足既有 `EverySkipFollowsTheFlagTests` 约束；
   - 新增可选真实端到端测试 `RealAppImageEndToEndTests.test_real_appimage_produces_identical_verified_zsync_twice`：同时设置 `INTCAD_REAL_APPIMAGE` 与 `INTCAD_PINNED_TOOLS` 时验证 `.upd_info`、两次生产 `produce` 输出字节一致及 `verify_zsync` 的 Length/SHA-1/MTime/块数；任一缺失明确跳过；
   - 仓库 tracked 文件 `git grep -nE '/home/hyjing|claude-1000|t9_r1_check' -- . ':!.superpowers'` 无命中。
3. **`.zsync` 头部收紧（P3）**：
   - 固定键序 `zsync → Filename → MTime → Blocksize → Length → Hash-Lengths → URL → SHA-1`，键序错乱拒绝；
   - `Blocksize` 必须为 2 的幂且 `1024 <= Blocksize <= 1048576`；
   - `Hash-Lengths`：`seq_matches ∈ {1,2}`、`rsum_bytes ∈ 1..4`、`checksum_bytes ∈ 3..16`；
   - 收紧依据：锁定 `zsyncmake 0.6.2-3ubuntu1` 实际输出固定键序，R1 输出为 `Blocksize: 4096`、`Hash-Lengths: 2,2,5`，合成/小文件实测为 Blocksize 2048、seq 1/2、weak 2、strong 3/4/5；范围在实测值外保留保守余量（1024–1 MiB 的 2 的幂；strong 3..16 对应 MD4 可用长度上界；weak 上限 4 对应 rsum 4 字节），若未来变更工具锁需重新核对。
   - 新增拒绝测试：Blocksize 3、512、2097152；Hash-Lengths `16,1,1`、`3,2,4`、`2,5,4`、`2,2,2`；键序错乱（首两键交换、末两键交换）；正例补充 Blocksize 1024/2048/4096/1048576。

## 红（每项反例，先于实现）

日志在 `/tmp/opencode/`：

- `.upd_info sh_type`：`test_linux_appimage_producer.py -k progbits -v`
  FAIL — `Ran 1 test`, `failures=3`（`nobits`、`null`、`strtab` 均未拒绝）；日志 `/tmp/opencode/t9-r1-red-progbits.log`
- `.zsync` 键序：`test_linux_appimage_zsync.py -k reordered -v`
  FAIL — `Ran 1 test`, `failures=1`（键序错乱被接受）；日志 `/tmp/opencode/t9-r1-red-reordered.log`
- `.zsync` Blocksize/Hash-Lengths：`test_linux_appimage_zsync.py -k malformed -v`
  FAIL — `Ran 1 test`, `failures=6`（Blocksize 3、512、2097152；`16,1,1`、`3,2,4`、`2,2,2` 被接受）；日志 `/tmp/opencode/t9-r1-red-malformed.log`
- 本机绝对路径：`grep -rn "/home/hyjing" .github`
  命中 `test_linux_appimage_zsync.py:288`；日志 `/tmp/opencode/t9-r1-red-abs-path.log`
- 严格工具模式下缺少历史 fixture：在 `INTCAD_REQUIRE_REAL_TOOLS=1` 且未设置可选 fixture 的容器运行 `test_linux_appimage_zsync.py -k real_r1 -v`
  FAIL — `Ran 1 test`, `failures=1`（`real_tools.missing()` 抛 `AssertionError ... (INTCAD_REQUIRE_REAL_TOOLS=1 requires the real tools)`）；日志 `/tmp/opencode/t9-r1-red-strict-fixture.log`
- 另一次全量 release-drafts 中间日志 `/tmp/opencode/t9-r1-jammy-release.log` 因新增直接 `SkipTest` 未加入既有 `OTHER_SKIPS` 白名单失败 1 项（`EverySkipFollowsTheFlagTests`），加入后见绿日志 `/tmp/opencode/t9-r1-jammy-release2.log`。

## 绿（聚焦、真实端到端、严格模式、完整套件）

- 聚焦反例：
  - `test_linux_appimage_producer.py -k progbits`：PASS — `Ran 1 test, OK`；日志 `/tmp/opencode/t9-r1-green-progbits.log`
  - `test_linux_appimage_zsync.py -k reordered`：PASS — `Ran 1 test, OK`；日志 `/tmp/opencode/t9-r1-green-reordered.log`
  - `test_linux_appimage_zsync.py -k malformed`：PASS — `Ran 1 test, OK`；日志 `/tmp/opencode/t9-r1-green-malformed.log`
  - `grep -rn "/home/hyjing" .github`：无命中（exit 1，空输出）；日志 `/tmp/opencode/t9-r1-green-abs-path.log`
- 模块聚焦（无环境变量）：
  - `test_linux_appimage_producer.py`：PASS — `Ran 6 tests, OK`；日志 `/tmp/opencode/t9-r1-green-producer.log`
  - `test_linux_appimage_zsync.py`：PASS — `Ran 12 tests, OK (skipped=2)`（两项真实测试明确因未设置 `INTCAD_REAL_APPIMAGE` 跳过）；日志 `/tmp/opencode/t9-r1-green-zsync.log`
- 真实端到端（rootless Docker 只读挂载 `/r1` 与 `/pinned`，`INTCAD_REAL_APPIMAGE=/r1/intcad-0.1.4-linux-x86_64.AppImage`、`INTCAD_PINNED_TOOLS=/pinned`、`INTCAD_REAL_APPIMAGE_SHA256=0ff14645…`）：
  - `test_linux_appimage_zsync.py -k real -v`：PASS — `Ran 2 tests, OK`；日志 `/tmp/opencode/t9-r1-green-real-e2e2.log`
  - 事实记录：R1 210,557,432 字节；`.upd_info` 正确；两次生产 `.zsync` 均 360,082 字节且 `identical True`；Blocksize 4096、Hash-Lengths `(2,2,5)`、51406 块、payload 359,842 字节、`MTime: Tue, 14 Nov 2023 22:13:20 +0000`；日志 `/tmp/opencode/t9-r1-green-facts.log`
- 严格工具模式：
  - `INTCAD_REQUIRE_REAL_TOOLS=1` + `/pinned` 运行 `test_linux_real_tools.py -k zsync -v`：PASS — `Ran 1 test, OK`；日志 `/tmp/opencode/t9-r1-green-real-tools-strict.log`
  - `INTCAD_REQUIRE_REAL_TOOLS=1` 且不设 `INTCAD_REAL_APPIMAGE` 运行 `test_linux_appimage_zsync.py -k real -v`：PASS — `Ran 2 tests, OK (skipped=2)`（明确跳过原因，未因历史 fixture 缺失失败）；日志 `/tmp/opencode/t9-r1-green-strict-fixture2.log`
- 完整套件（清理 `RUSTC_WRAPPER`、`RUSTC_WORKSPACE_WRAPPER`、全部 `SCCACHE_*`；容器 `--network none --user 1000:1000 -e HOME=/tmp --tmpfs /tmp:rw,exec,nosuid,size=2g`）：
  - Jammy release-drafts（挂载 `/r1`、`/pinned` 并设置上述两个环境变量）：`python3 -B -m unittest discover -s .github/release-drafts -p 'test_*.py'`
    PASS — `Ran 928 tests, OK (skipped=14)`；日志 `/tmp/opencode/t9-r1-jammy-release2.log`
  - Jammy scripts（哈希锁定 SDK，离线 wheels，`INTCAD_REQUIRE_PINNED_SDK=1`）：
    PASS — `Ran 603 tests, OK (skipped=4)`；日志 `/tmp/opencode/t9-r1-jammy-scripts2.log`
  - protected caller lint（`SHELLCHECK=/nix/store/bspf6ka6ck7dlfy00vgpgdkr81sbmi2m-shellcheck-0.11.0-bin/bin/shellcheck python3 -B .github/scripts/check-protected-caller-lint.py`）：PASS — exit 0，`Ran 37 tests, OK`，仅已知 actionlint `queue` 诊断；日志 `/tmp/opencode/t9-r1-lint.log`
  - `git diff --check`：PASS — exit 0；`git status` clean（报告为忽略文件）。

## 测试数变化

- release-drafts：925 → 928（+3：`test_linux_appimage_producer` +1、`test_linux_appimage_zsync` +2：`test_refuses_reordered_header_keys` 与 `RealAppImageEndToEndTests`）。
- scripts：603 → 603（无变化）。

## 局限（第 1 轮）

- 真实 R1 与锁定 `zsyncmake` 仍为可选本地只读挂载（`/r1`、`/pinned`），不进入提交；未设置环境变量时真实测试跳过。
- 收紧的 Blocksize/Hash-Lengths 范围以锁定 `zsyncmake 0.6.2-3ubuntu1` 实际输出和 zsync 参数语义为依据；若未来更换工具版本需重新核对。
- hosted `upload-artifact`、云端作业、T10 消费与发布仍未运行；未推送、未开 PR、未委派。

---

# 第 2 轮小修（基线 78665a4262c124353bb5e52b2fb598e49048e14b）

## 提交

- `8cfdcc3e8d26dd51e7852293c1f36ec81f68d09d` — `Accept prefixed real AppImage digest and fix non-default zsync URL test`
- 仅本地提交；未委派、未推送、未云端、未读取 secret、未启用打包或发布；工作树 clean。

## 修复内容

1. **`INTCAD_REAL_APPIMAGE_SHA256` 格式**：`local_real_appimage()` 现在接受仓库通行的 `sha256:<64 位小写十六进制>`，并兼容裸 64 位小写十六进制；其他格式（大写、错误前缀、长度不符、前后空格、空值等）以明确配置错误失败：
   `INTCAD_REAL_APPIMAGE_SHA256 must be sha256:<64 lowercase hex> or 64 lowercase hex`。
   格式合法但摘要不符仍以 `INTCAD_REAL_APPIMAGE_SHA256 does not match the configured AppImage` 失败。
   新增测试 `test_real_appimage_sha256_accepts_prefixed_and_bare_values` 与 `test_real_appimage_sha256_rejects_other_formats_and_mismatch`。
2. **非 0.1.4 版本文件名 URL**：`zsync_bytes()` 的 `url` 默认改为随 `name`（显式传入 `url` 仍优先）；真实读取测试 `test_real_r1_appimage_update_info_and_zsync_parser` 同时显式传入 `url=path.name`。新增合成用例 `test_accepts_non_default_release_file_name_with_matching_url`，使用 `intcad-0.4.2-linux-x86_64.AppImage` 作为 Filename 与 URL 并通过 `verify_zsync`。

## 红（先于修复）

- 非 0.1.4 文件名合成用例：`test_linux_appimage_zsync.py -k non_default -v`
  ERROR — `Ran 1 test`, `errors=1`（`AppImage zsync URL differs from the release file name`）；日志 `/tmp/opencode/t9-r2-red-non-default.log`
- 摘要配置格式：`test_linux_appimage_zsync.py -k sha256 -v`
  FAIL — `Ran 2 tests`, `failures=9`（`sha256:` 前缀值被拒绝，非法格式仅落入 `does not match`，无法区分配置错误）；日志 `/tmp/opencode/t9-r2-red-sha256.log`

## 绿

容器统一参数：`--network none --user 1000:1000 -e HOME=/tmp --tmpfs /tmp:rw,exec,nosuid,size=2g`，挂载 `-v "$PWD:/work:ro" -w /work`，宿主清理 `RUSTC_WRAPPER`、`RUSTC_WORKSPACE_WRAPPER`、全部 `SCCACHE_*`。

- 聚焦：
  - `test_linux_appimage_zsync.py -k non_default -v`：PASS — `Ran 1 test, OK`；日志 `/tmp/opencode/t9-r2-green-non_default.log`
  - `test_linux_appimage_zsync.py -k sha256 -v`：PASS — `Ran 2 tests, OK`；日志 `/tmp/opencode/t9-r2-green-sha256.log`
  - `test_linux_appimage_zsync.py -v`（无真实 fixture 环境）：PASS — `Ran 15 tests, OK (skipped=2)`；日志 `/tmp/opencode/t9-r2-green-module.log`
- 真实测试（rootless Docker 只读挂载 `/r1`、`/pinned`，设 `INTCAD_REAL_APPIMAGE=/r1/intcad-0.1.4-linux-x86_64.AppImage`、`INTCAD_PINNED_TOOLS=/pinned`、`INTCAD_REAL_APPIMAGE_SHA256=sha256:0ff146453981ecb5a8f143e7822fe41881effd4457a0ed291c04dc3e83f13044`）：
  - `test_linux_appimage_zsync.py -k real -v`：PASS — `Ran 4 tests, OK`（含摘要正向/反向配置测试与两项真实 R1 测试）；日志 `/tmp/opencode/t9-r2-green-real-e2e.log`
- 完整套件：
  - Jammy release-drafts（标准环境，无真实 fixture/工具环境变量）：
    `python3 -B -m unittest discover -s .github/release-drafts -p 'test_*.py'`
    PASS — `Ran 931 tests, OK (skipped=17)`；日志 `/tmp/opencode/t9-r2-jammy-release.log`
    **跳过数更正**：无真实 fixture/工具环境时 release-drafts 为 `skipped=17`（既有 14 + 3 项可选真实测试：锁定 zsyncmake 真实工具测试、真实 AppImage 读取测试、真实端到端测试），而非此前记录的 `skipped=14`；`skipped=14` 仅在设置 `/r1`、`/pinned` 及相关环境变量后真实测试全部运行通过时成立。
  - Jammy scripts（哈希锁定 SDK，离线 wheels，`INTCAD_REQUIRE_PINNED_SDK=1`）：
    PASS — `Ran 603 tests, OK (skipped=4)`；日志 `/tmp/opencode/t9-r2-jammy-scripts.log`
- protected caller lint：
  `SHELLCHECK=/nix/store/bspf6ka6ck7dlfy00vgpgdkr81sbmi2m-shellcheck-0.11.0-bin/bin/shellcheck python3 -B .github/scripts/check-protected-caller-lint.py`
  PASS — exit 0，`Ran 37 tests, OK`，仅已知 actionlint `queue` 诊断；日志 `/tmp/opencode/t9-r2-lint.log`
- `git diff --check`：PASS — exit 0；tracked 文件 grep `/home/hyjing|claude-1000|t9_r1_check` 无命中。

## 测试数变化

- release-drafts：928 → 931（+3：`test_accepts_non_default_release_file_name_with_matching_url`、`test_real_appimage_sha256_accepts_prefixed_and_bare_values`、`test_real_appimage_sha256_rejects_other_formats_and_mismatch`）；标准无 fixture 环境 skipped=17。
- scripts：603 → 603（无变化）；skipped=4。

## 局限（第 2 轮）

- 真实 R1 与锁定 `zsyncmake` 仍需通过可选只读挂载 `/r1`、`/pinned` 与对应环境变量启用；未设置时三个真实测试明确跳过（构成标准套件 `skipped=17`）。
- 未运行 hosted `upload-artifact`、云端作业、T10 消费或发布；未推送、未开 PR、未委派。
