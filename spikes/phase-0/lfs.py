"""Compares the status of files with downloaded Git LFS content against Git with the LFS program.
Usage: lfs.py <phase0-core binary> <folder with git-lfs> <new empty folder> [URL of a real LFS repository]"""
import hashlib, os, subprocess, sys, time
from pathlib import Path
BIN, LFS, OUT = sys.argv[1], sys.argv[2], Path(sys.argv[3]).resolve()
OUT.mkdir(parents=True)
cfg = OUT/"gitconfig"
cfg.write_text('[user]\n name = t\n email = t@example.com\n[filter "lfs"]\n clean = git-lfs clean -- %f\n smudge = git-lfs smudge -- %f\n process = git-lfs filter-process\n required = true\n')
GIT = {**os.environ, "PATH": f"{LFS}:{os.environ['PATH']}", "GIT_CONFIG_GLOBAL": str(cfg), "GIT_CONFIG_SYSTEM": "/dev/null"}
# The core gets the same configuration, but no git-lfs on the PATH.
def git(d, *a, **env): return subprocess.run(["git", *a], cwd=d, env={**GIT, **env}, check=True, capture_output=True, text=True).stdout
def want(d):
    out = set()
    for l in git(d, "--no-optional-locks", "status", "--porcelain=v2", "--no-renames", "--untracked-files=all").splitlines():
        f = l.split(" ", 8)
        if l[0] == "?": out.add("unstaged U " + l[2:]); continue
        if f[1][0] != ".": out.add(f"staged {f[1][0]} {f[8]}")
        if f[1][1] != ".": out.add(f"unstaged {f[1][1]} {f[8]}")
    return out
def check(name, d):
    # The core first: Git with LFS could refresh something.
    index = hashlib.sha256((d/".git/index").read_bytes()).digest()
    t = time.time(); got = {}
    for lib in ("gix", "git2"):
        r = subprocess.run([BIN, "status", lib, str(d)], env={**GIT, "PATH": "/nowhere"}, capture_output=True, text=True)
        got[lib] = (set(r.stdout.splitlines()) if r.returncode == 0 else {"error " + r.stderr[-150:]}, r.stderr.split("ms=")[-1].split()[0])
    same = index == hashlib.sha256((d/".git/index").read_bytes()).digest()
    w = want(d)
    print(f"{name:34} changes={len(w)} index_unchanged={same}", *(f"{l}={'ok' if g == w else 'DIFF ' + str(sorted(g ^ w)[:4])} {ms}ms" for l, (g, ms) in got.items()), flush=True)

src = OUT/"src"; src.mkdir(); git(src, "init", "-q")
(src/".gitattributes").write_text("*.bin filter=lfs diff=lfs merge=lfs -text\n")
files = {"a.bin": b"A" * 5000, "same-size.bin": b"B" * 5000, "longer.bin": b"C" * 5000, "gone.bin": b"D" * 10, "staged.bin": b"E" * 10, "touched.bin": os.urandom(3_000_000), "empty.bin": b"", "with space \u00e9.bin": b"F" * 99}
for n, b in files.items(): (src/n).write_bytes(b)
(src/"text.txt").write_text("text\n")
# A pointer in a file that no attribute sends to LFS is ordinary text.
(src/"lookalike.txt").write_text(f"version https://git-lfs.github.com/spec/v1\noid sha256:{hashlib.sha256(b'x' * 7).hexdigest()}\nsize 7\n")
git(src, "add", "."); git(src, "config", "core.quotePath", "false"); git(src, "commit", "-qm", "1")
assert "git-lfs.github.com" in git(src, "show", "HEAD:a.bin")
check("downloaded, untouched", src)
for n in files: os.utime(src/n, (1, 1))
check("downloaded, only dates changed", src)
(src/"same-size.bin").write_bytes(b"b" * 5000); (src/"longer.bin").write_bytes(b"C" * 5001); (src/"gone.bin").unlink()
(src/"staged.bin").write_bytes(b"new"); git(src, "add", "staged.bin"); os.utime(src/"staged.bin", (1, 1))
(src/"lookalike.txt").write_bytes(b"x" * 7); (src/"new.bin").write_bytes(b"new")
check("changed, deleted, staged, new", src)

if len(sys.argv) > 4:
    real = OUT/"real"
    git(OUT, "clone", "-q", "--depth", "1", sys.argv[4], str(real), GIT_LFS_SKIP_SMUDGE="1"); check("real, pointers only", real)
    git(real, "lfs", "pull"); check("real, downloaded", real)
    names = git(real, "lfs", "ls-files", "-n").splitlines()
    print("   sizes", {n: (real/n).stat().st_size for n in names})
    for n in names: os.utime(real/n, (1, 1))
    check("real, only dates changed", real)
    with open(real/names[0], "r+b") as f: f.write(b"changed")
    check("real, one file changed", real)

big = OUT/"big"; big.mkdir(); git(big, "init", "-q"); (big/".gitattributes").write_text("*.bin filter=lfs -text\n")
with open(big/"big.bin", "wb") as f:
    for _ in range(512): f.write(os.urandom(1 << 20))
git(big, "add", "."); git(big, "commit", "-qm", "1"); os.utime(big/"big.bin", (1, 1))
check("512 MB, only date changed", big)
