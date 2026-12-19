"""Rebuild historical bytes only. Do not run Git or JJ in the result."""
import gzip, hashlib, json, os, shutil, subprocess, sys, zlib
import argparse
from pathlib import Path

os.umask(0o077)
a = Path(__file__).resolve().parent
base = a.parent.parent
parser = argparse.ArgumentParser()
parser.add_argument('snapshot',type=Path)
parser.add_argument('pre',type=Path,nargs='?')
parser.add_argument('--salvage',action='store_true',help='omit unavailable external files; exit 2 if incomplete')
args = parser.parse_args()
missing = []
out = args.snapshot.absolute()
if not __debug__ or out.exists() or out.is_symlink():
    sys.exit('Use normal Python and a fresh output path in a private scratch directory')
out.mkdir(mode=0o700)
streams, saved, dirs = {}, {}, []

def blob(repo, oid):
    if repo not in streams:
        streams[repo] = subprocess.Popen(['git','--no-lazy-fetch','--no-replace-objects','-C',base/repo,'cat-file','--batch'],stdin=subprocess.PIPE,stdout=subprocess.PIPE)
    proc = streams[repo]
    proc.stdin.write((oid+'\n').encode()); proc.stdin.flush()
    header = proc.stdout.readline().decode().split()
    if header == [oid,'missing'] and args.salvage:
        return None
    assert header[:2] == [oid,'blob'], header
    b = proc.stdout.read(int(header[2]))
    assert proc.stdout.read(1) == b'\n'
    return b

with gzip.open(a/'manifest.jsonl.gz','rt') as rows, open(a/'delta','rb') as data:
    for line in rows:
        p, mode, ns, kind, ref, size, digest = json.loads(line)
        f = out/p
        assert not Path(p).is_absolute() and '..' not in Path(p).parts
        if kind == 'dir':
            if p != '.': f.mkdir()
            dirs.append((f, mode, ns)); continue
        if kind == 'link':
            f.symlink_to(ref)
        else:
            if kind == 'live':
                src = base/ref
                if (a/'pins'/digest).is_file(): src = a/'pins'/digest
                if args.salvage and (not src.is_file() or src.resolve() != src):
                    missing.append(p); continue
                assert src.resolve() == src and src.is_file(), src
                shutil.copyfile(src, f)
            elif kind == 'git':
                if args.salvage and not (base/ref[0]/'.git').is_dir():
                    missing.append(p); continue
                content = blob(*ref)
                if content is None:
                    missing.append(p); continue
                f.write_bytes(content)
            elif kind == 'repeat': shutil.copyfile(saved[digest], f)
            else:
                assert kind == 'delta'
                data.seek(ref[0]); f.write_bytes(zlib.decompress(data.read(ref[1])))
                saved[digest] = f
            with f.open('rb') as stream:
                valid = f.stat().st_size == size and hashlib.file_digest(stream,'sha256').hexdigest() == digest
            if not valid and args.salvage and kind == 'live':
                f.unlink(); missing.append(p); continue
            assert valid, p
            f.chmod(mode)
        os.utime(f, ns=(ns,ns), follow_symlinks=False)
for proc in streams.values():
    proc.stdin.close(); assert proc.wait() == 0
for f, mode, ns in reversed(dirs):
    f.chmod(mode); os.utime(f, ns=(ns,ns))
if args.pre:
    pre = args.pre.absolute(); pre.mkdir(mode=0o700)
    old = a.parent/'cleanup-20261214'
    cmd = ['rsync','-aHAX','--exclude=/RESTORE.md',str(old/'client-pre-restore-delta')+'/',pre]
    subprocess.run(cmd,check=True)
    for item in (old/'duplicate-paths.txt').read_text().splitlines():
        assert item and not Path(item).is_absolute() and '..' not in Path(item).parts
        assert not (pre/item).exists()
        subprocess.run(['cp','-a','--reflink=auto',out/'client/snapshot'/item,pre/item],check=True)
    subprocess.run(cmd,check=True)
if missing:
    for p in missing: print('MISSING:',p,file=sys.stderr)
    sys.exit(2)
print('Verified historical files. Absolute Git pointers are unsafe; isolate before use.')
