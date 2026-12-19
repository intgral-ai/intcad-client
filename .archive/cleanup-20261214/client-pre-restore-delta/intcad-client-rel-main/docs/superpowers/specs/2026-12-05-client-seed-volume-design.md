# Client seed volume

The first protected Jammy no-OIDC attempt stopped on `EOPNOTSUPP` enabling fs-verity on `/tmp`. Provision a run-owned 64 MiB ext4 image with the verity feature; the seed is the only build data on it. Mount it at a fresh controller-owned path with `nodev,nosuid,noexec`, independently verify the exact loop backing file and mount flags, and unmount normally on exit. Never fall back to an unsealed seed or another runner.

The no-OIDC capability lane uses only synthetic bytes. It must prove fs-verity, nested seed mount controls, PID translation and distinct sockets before reporting PASS. Keep live copy and both S3 paths disabled. Successful host capability is not full Desktop or S3 acceptance.
