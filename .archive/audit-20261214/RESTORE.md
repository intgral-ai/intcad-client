# 本机审计恢复（取代 cleanup-20261214/RESTORE.md 的旧基线路径）

从 intgral 根运行；Python 3.11+、Git、rsync、GNU cp。保持私有，使用空的隔离路径，预留 16 GiB：

```bash
set -eu
umask 077
a=.archive/audit-20261214
sha256sum --quiet -c "$a/SHA256SUMS"
sha256sum --quiet -c "$a/chain.sha256"
w=$(mktemp -d /tmp/opencode/recover.XXXXXXXX)
python3 "$a/restore.py" "$w/audit" "$w/pre-restore"
echo "$w"
```

`$w/audit` 等价旧根，`$w/audit/client/snapshot` 为旧基线。省略第二个输出参数只重建审计。历史说明以恢复后的 README.md、trees.tsv、branches.tsv 和 client/ 下记录为准。旧 rel-main 复制期间有并发写入，不视为可靠恢复点。只提取文件；副本中有指向正式仓库的绝对 Git/JJ 路径，校正双向 worktree、外部仓库路径及相关配置并隔离前不要在副本执行 Git/JJ。

## 依赖与失效处理

这是差异归档，不独立于本机。Git 内容取自 intcad 和 intcad-client 的可达对象（按原始 blob ID，非当前工作文件），保留引用。external.tsv 按 SHA256、字节数、相对路径列出 17 个已对比的大文件，包含本机旧清理包、cs-migration 演练 pack、两仓对象包及索引。GC/repack、迁移、清缓存可能改变它们，尤其 intcad-client 的 tmp_pack_9o2JJI。维护前先核验并将会消失的原件按 SHA256 文件名置于本目录 pins/；脚本优先使用它们。检查命令：

```bash
awk -F '\t' '{print $1 "  " $3}' .archive/audit-20261214/external.tsv | sha256sum --quiet -c -
```

缺失时优先按哈希找回原件。若无法找回，在新路径加 `--salvage` 提取剩余内容，退出码 2 并列出缺项，不是完整恢复。不要改写正式仓库。旧 pre-restore 还依赖 cleanup-20261214 下 duplicate-paths.txt 与 client-pre-restore-delta（排除新 RESTORE.md，保留目录时间）。

## 证据

原 du -sB1 13238284288，du -sb 12648868065；写时复制使实际物理释放量不可由 du 推算。summary.tsv 为类别、条目数、常规文件字节数及分区。manifest.jsonl.gz 每行依次为路径、mode、mtime_ns、类型、来源、长度、SHA256；delta 为按偏移/长度索引的 zlib 唯一内容，repeat 按摘要复用。原件无多硬链常规文件、无 xattr，属当前用户及组。只读 Git rev-list --all 与 cat-file --batch 均在正式仓库执行，未在副本调用 Git/JJ。

本机隔离演练：原基线按旧说明先重建 pre-restore；新脚本从差异重建审计及 pre-restore。两对目录分别用 rsync -aHAXnic --modify-window=-1 --delete 校验，均 0 差异。只验证历史文件，不验证可运行性。可见进程检查不覆盖其他用户和 VM。
