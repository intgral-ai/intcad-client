# 本机整理记录

`inventory.tsv` 为决策前清单，`actions.tsv` 为实际变更。以 `intgral/` 为根。
已移除的 worktree 保留原本地分支，核对 SHA 后从原主仓库 `git worktree add`。
`server-ci/` 内文件按 actions 中原名恢复，不覆盖现有文件。两处 Cargo 产物可重新构建。

## 客户端审计差异

旧基线已改为按需重建。见 `../audit-20261214/RESTORE.md` 的依赖清单、验证与恢复步骤。
本目录 `client-pre-restore-delta` 和 `duplicate-paths.txt` 仍为恢复链的一部分，请勿单独删除。
重建审计和旧 pre-restore（从 intgral 根目录执行）：

```bash
set -eu
umask 077
a=.archive/audit-20261214
sha256sum --quiet -c "$a/SHA256SUMS"
sha256sum --quiet -c "$a/chain.sha256"
out=$(mktemp -d /tmp/opencode/rebuild.XXXXXXXX)
python3 "$a/restore.py" "$out/audit" "$out/pre-restore"
echo "$out"
```

原件与演练结果已用 `rsync -aHAXnic --delete` 比对。恢复后仍是**历史快照**：
旧 rel-main 存在并发写入，非可靠恢复点。Git 绝对路径指针可能指向现役仓库，
必须先在隔离副本中改正双向指针，不能直接执行 checkout/reset/repair。
