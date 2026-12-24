"""Compares each library with the reference command and proves nothing was written or run.
Usage: check.py <phase0-core binary> <fixtures dir> [extra repository...]"""
import hashlib, os, subprocess, sys
from pathlib import Path
from concurrent.futures import ThreadPoolExecutor
BIN, FIX, EXTRA = sys.argv[1], Path(sys.argv[2]).resolve(), [Path(p).resolve() for p in sys.argv[3:]]
def run(*a, **k): return subprocess.run(*a, stdin=subprocess.DEVNULL, timeout=30, **k)
REF = "git --no-optional-locks status --porcelain=v2 --no-renames --untracked-files=all --ignore-submodules=dirty -z -- .".split()

def snapshot(root):
    out = {}
    for d, ds, fs in os.walk(root):
        for n in ds + fs + ["."]:
            p = os.path.join(d, n); st = os.lstat(p)
            h = os.readlink(p) if os.path.islink(p) else hashlib.sha256(open(p, "rb").read()).hexdigest() if os.path.isfile(p) else ""
            out[p] = (st.st_mtime_ns, st.st_mode, h)
    return out

def reference(d, env):
    r = run(REF, cwd=d, env=env, capture_output=True)
    if r.returncode: return "error: " + r.stderr.decode().strip()[:200]
    out = set()
    top = run(["git", "rev-parse", "--show-prefix"], cwd=d, env=env, capture_output=True, text=True, encoding="utf-8").stdout.strip()
    for l in r.stdout.decode().split("\0"):
        if l.startswith("? "): out.add("unstaged U " + l[2:])
        elif l.startswith("u "): out.add("conflict C " + l.split(" ", 10)[10])
        elif l.startswith("1 "):
            f = l.split(" ", 8)
            if f[1][0] != ".": out.add(f"staged {f[1][0]} {f[8]}")
            if f[1][1] != ".": out.add(f"unstaged {f[1][1]} {f[8]}")
    return out

def env_for(d):
    return {**os.environ, "GIT_CONFIG_GLOBAL": str(FIX/"none/gitconfig"), "GIT_CONFIG_SYSTEM": str(FIX/("system" if d.name == "crlf-system" else "none")/"gitconfig")}

def case(d):
    root = FIX/"worktree-main" if d.name == "worktree" else FIX/d.relative_to(FIX).parts[0] if FIX in d.parents else d
    name = d.name if d.parent == FIX else str(d.relative_to(FIX)) if FIX in d.parents else d.name
    env, res = env_for(d), {}
    for lib in ("gix", "git2"):
        roots = {root, d}; before = [snapshot(r) for r in roots]
        r = run([BIN, "status", lib, str(d)], env=env, capture_output=True, text=True, encoding="utf-8")
        wrote = before != [snapshot(r) for r in roots]
        got = set(l.rstrip("/") for l in r.stdout.splitlines()) if r.returncode == 0 else "error: " + r.stderr.strip()[-160:]
        res[lib] = (got, wrote)
    want = reference(d, env)
    if isinstance(want, set): want = {l.rstrip("/") for l in want}
    lines = []
    for lib, (got, wrote) in res.items():
        ok = got == want
        lines.append(f"{name:14} {lib:5} {'ok  ' if ok else 'DIFF'} {'WROTE' if wrote else 'clean'} changes={len(want) if isinstance(want, set) else want}")
        if not ok: lines.append(f"    {got}" if isinstance(got, str) or isinstance(want, str) else f"    missing={sorted(want-got)[:6]} extra={sorted(got-want)[:6]}")
    return "\n".join(lines)

skip = {"none", "traces", "system", "submodule-src", "partial-src", "worktree-main", "hostile"}
cases = sorted(d for d in FIX.iterdir() if d.is_dir() and d.name not in skip) + [FIX/"subfolder/dir", FIX/"subfolder/dir/deep"] + EXTRA
with ThreadPoolExecutor(4) as ex:
    for l in ex.map(case, cases): print(l, flush=True)

h, tr = FIX/"hostile", FIX/"traces"
for lib in ("gix-raw", "gix", "git2"):
    for t in tr.iterdir(): t.unlink()
    b = snapshot(h)
    s = run([BIN, "status", lib, str(h)], env=env_for(h), capture_output=True, text=True, encoding="utf-8").stdout.split("\n")
    for f in "fpt": run([BIN, "diff", lib, str(h), f + ".txt"], env=env_for(h), capture_output=True)
    print(f"hostile        {lib:8} traces={sorted(t.name for t in tr.iterdir())} wrote={b != snapshot(h)} status={[x for x in s if x]}")
for t in tr.iterdir(): t.unlink()
run(REF, cwd=h, env=env_for(h), capture_output=True); print("hostile        git      traces=", sorted(t.name for t in tr.iterdir()), "(control)")
