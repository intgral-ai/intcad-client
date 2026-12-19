# 低频仓库恢复（本机私有）

日常从 GitHub 的 `intgral-ai/{intcad-doc,intcad-releases,design-system}` 读取。`*.wt`、`*.refs`、`*.remote` 是回收时的路径、引用与远端记录，不要批量覆盖当前引用。`pushed` 记录两个私有归档分支，未合入 main。`lfs-verified` 是实测下载并校验的历史对象 SHA-256；设计资产需要 Git LFS。

`checkouts.tsv` 按仓库、路径、HEAD、已核对文件数、忽略项数、du 字节数记录。`removed.tsv` 是实际移除项。构建产物、依赖和缓存不恢复。`readiness-local` 是 `doc-014-readiness` 原 `.superpowers`，按需单独取用。`*.jj` 是本机 JJ 元数据，只在隔离环境核对工作区和 Git 目录映射后使用。`snapshots.tsv` 列出已解除对象库依赖的历史 OpenCode 快照。

## 需要本地历史时

从工作区根运行，先按本机规则取得目标仓库。以下仅针对新建、无本地工作的隔离恢复目录，勿在共享 checkout 操作。`*.pack` 只有远端未覆盖的对象，缺少远端基线时不能单独使用。需要私有仓库读权限。不要将本机恢复引用、评审材料或 JJ 数据推到远端。

```bash
set -eu
a="$PWD/.archive/remote-20261214"
repo=intcad-doc  # 或 intcad-releases
dest="$PWD/$repo"
git -C "$dest" fetch origin '+refs/heads/*:refs/remotes/origin/*' '+refs/pull/*/head:refs/local-recovery/pr/*' --tags
git -C "$dest" index-pack --stdin --keep='local recovery objects' < "$a/$repo.pack"
git -C "$dest" cat-file --batch-check='%(objectname)' < "$a/$repo.unique" | cmp - "$a/$repo.unique"
git -C "$dest" fsck --full --no-dangling
```

按 `*.refs` 查旧提交号，再用 `git -C "$dest" worktree add --detach 新路径 提交号`。原 `refs/archive/repro-20261214/` 的 12 个提交按同样方式提取。若远端历史变化，先按 `*.remote` 查找缺失的基线；缺失时不要把恢复当作完整。原工作区目录名不是要求重新创建的路径。
