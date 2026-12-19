# 2026-12-14 客户端恢复入口（本文件不是历史数据）

上级 RESTORE.md 中旧的 `.intcad-audit-20261214/client/snapshot` 已改为按需重建。
从 intgral 根运行以下命令，使用本机两仓与私有差异；预留约 16 GiB。

```bash
set -eu
umask 077
w=$(mktemp -d /tmp/opencode/recover.XXXXXXXX)
a=.archive/audit-20261214
sha256sum --quiet -c "$a/chain.sha256"
python3 "$a/restore.py" "$w/audit" "$w/pre-restore"
echo "$w"
```

脚本从 `$w/audit/client/snapshot` 取 17 个路径并合并本目录，排除本说明。
详见 `../../audit-20261214/RESTORE.md`。旧 rel-main 复制时有并发写入；
切勿直接在恢复目录运行 Git/JJ，旧绝对指针可能写入现役仓库。
