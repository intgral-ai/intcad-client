import assert from "node:assert/strict";
import fs from "node:fs";

assert.equal(process.platform, "linux");
assert.equal(process.arch, "x64");
assert.equal(process.version, "v22.23.4");
assert.equal(process.report.getReport().header.glibcVersionRuntime, "2.35");
assert.notEqual(process.getuid(), 0);
const status = fs.readFileSync("/proc/self/status", "utf8");
for (const field of ["CapEff","CapPrm","CapBnd","CapAmb"]) assert.match(status, new RegExp(`^${field}:\\s+0+$`, "m"));
assert.match(status, /^NoNewPrivs:\s+1$/m);
const host = process.argv[2].split(",");
const ns = ["mnt","user","net","ipc","pid","uts","cgroup"];
assert.equal(host.length, ns.length);
ns.forEach((name, i) => {
  assert.match(host[i], /^\d+$/);
  assert.notEqual(String(fs.statSync(`/proc/self/ns/${name}`).ino), host[i], `${name} namespace shared`);
});
assert.deepEqual(fs.readdirSync("/sys/class/net"), ["lo"]);
assert.deepEqual(fs.readdirSync("/spool"), []);
const allowed = new Set(("/ /inputs /spool /etc/passwd /etc/group /etc/hostname /run/.containerenv /tmp /var/tmp /run /dev " +
  "/dev/shm /dev/null /dev/zero /dev/full /dev/tty /dev/random /dev/urandom /dev/pts /dev/mqueue /sys /sys/fs/cgroup " +
  "/sys/devices/virtual/powercap /sys/firmware /proc /proc/acpi /proc/scsi /proc/kcore /proc/keys /proc/timer_list " +
  "/proc/interrupts /proc/asound /proc/bus /proc/fs /proc/irq /proc/sys /proc/sysrq-trigger").split(" "));
const mounts = new Map();
for (const line of fs.readFileSync("/proc/self/mountinfo","utf8").trim().split("\n")) {
  const [, , , , path, mode] = line.split(" ");
  assert(allowed.has(path) && !mounts.has(path), `unexpected mount: ${path}`);
  mounts.set(path, mode.split(","));
}
for (const path of ["/", "/inputs"]) assert(mounts.get(path)?.includes("ro"), `${path} must be immutable`);
assert(mounts.get("/spool")?.includes("rw"));
