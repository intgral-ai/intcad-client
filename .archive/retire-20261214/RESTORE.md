# 2026-12-14 本机临时仓库退役

从 `intgral/` 执行。这里不是完整备份；不需要恢复根目录里的临时 clone。

- `intcad-platform` 是正式 Platform 对象库。`imported.refs` 记录两个临时仓库的 12 个本地分支，`history-pins` 为不依赖 reflog 的本机历史引用，勿随意清除或推送。主 checkout 的 `main` 原本未出生，未切分支或重建索引。
- `transfer.tsv` 中 verified 行记录继续使用的 7 个工作区的实际路径、旧副本位置、提交、分支、索引和状态摘要；旧副本均已用非强制 `git worktree remove` 回收。三份 `*.patch` 保留无法从原仓库还原的本地改动，第四份 `platform-014-ruling-spike.patch` 可按下方命令重建。只在原 HEAD 的新干净工作区使用 `git apply --check` 后应用，不要重复应用到已有修改的工作区。旧关联工作区的忽略项仍在现役路径。
- `.dev/git/solidcore.git` 是本机无工作目录的拉取源，不能当普通缓存清理。保存 `master` 和 `stage/platform-union-a445`；旧仓无有效远端，其悬空 `origin/HEAD` 未迁移。增量 bundle 已从此源复现后移除。
- `all`、`unlinked.tsv` 记录 61 个旧 alternates 路径和断开前的引用/索引摘要。使用 Btrfs reflink 分配真实独立的对象包，已移除临时传输包。`final-fsck.tsv` 是退役后 58 个留存库的核验结果；另 1 个是退役的 Platform 主目录，2 个为 `external-clean.tsv` 中已核验的重复缓存。重建这两份源码可用正式 Platform 库的 `764435cc61758ad89d38c46ae6faaf14e82cc5ed`。
- `remotes.tsv` 和 `platform-remotes.tsv` 为 12 个 SolidCore 和 18 个 Platform 本机拉取地址变更。历史 OpenCode 快照的目录身份仍为旧路径，但对象独立，不必重建旧目录。
- 审计资料的恢复说明在 `../audit-20261214/RESTORE.md`。历史 Git pack 等依赖的字节必须保持不变方可重建完整快照；维护相关仓库前请先核对 `external.tsv`。

## 后续回收

`worktree-removals.tsv` 记录工作区原路径、仓库、HEAD、保留分支、du 字节数、文件数及受保护的旧提交。按需用 `git -C 仓库 worktree add 原路径 分支` 恢复；分支已移动时改用 `--detach 原路径 HEAD`。`intcad-doc` 已转为远端按需读取，旧 `refs/archive/repro-20261214/` 见[远端化恢复说明](../remote-20261214/RESTORE.md)，不要推送。

`external-removals.tsv` 记录后续回收的临时 checkout（原路径、源 Git 库、HEAD、文件数、du 字节数）。Platform 从正式仓库恢复；native 从本机 Cargo Git 库 `solidcore-dc12a82712643b63` 的 `refs/commit/b8847093a112c576a5da026969be3a409e37cc39` 恢复，清理 Cargo 缓存前须核对该来源。仅提取源码时可在新空目录执行 `git --git-dir=源对象库的Git目录 archive HEAD的完整提交号 | tar -x`；需要精确 checkout 时使用临时索引和 `git checkout-index`，保留被归档属性排除的文件。

以下命令只在隔离路径中生成已回收的清单、增量包及补丁，不更改在用索引：

```bash
set -eu
a="$PWD/.archive/retire-20261214"
w=$(mktemp -d /tmp/opencode/repro.XXXXXXXX)
git -C intcad-platform rev-list --objects --no-object-names --stdin < "$a/platform.oids.roots" | LC_ALL=C sort -u > "$w/platform.oids"
git -C .dev/git/solidcore.git rev-list --objects --no-object-names --stdin < "$a/solidcore.oids.roots" | LC_ALL=C sort -u > "$w/solidcore.oids"
git -C .dev/git/solidcore.git bundle create "$w/solidcore-stage.bundle" refs/heads/master refs/heads/stage/platform-union-a445 '^master^1' '^master^2'
(
  export GIT_INDEX_FILE="$w/index"
  base=4980abafa4cf6e2c1069a76d3f2e65770a6091b1
  git -C intcad-platform read-tree "$base"
  git -C intcad-platform update-index --index-info < "$a/ruling.index-info"
  git -C intcad-platform diff --cached --binary --no-ext-diff --no-textconv --abbrev=7 "$base" > "$w/platform-014-ruling-spike.patch"
)
(cd "$w" && sha256sum -c "$a/regenerated.sha256")
```
