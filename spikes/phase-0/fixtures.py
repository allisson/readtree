"""Creates one small repository per case of the spec. Usage: fixtures.py <empty dir>"""
import os, subprocess, sys
from pathlib import Path
from concurrent.futures import ThreadPoolExecutor

ROOT = Path(sys.argv[1]).resolve()
EMPTY = ROOT/"none/gitconfig"; EMPTY.parent.mkdir(parents=True); EMPTY.touch()  # /dev/null is not a file on Windows
ENV = {**os.environ, "GIT_CONFIG_GLOBAL": str(EMPTY), "GIT_CONFIG_SYSTEM": str(EMPTY), "GIT_AUTHOR_NAME": "t", "GIT_AUTHOR_EMAIL": "t@t",
       "GIT_COMMITTER_NAME": "t", "GIT_COMMITTER_EMAIL": "t@t", "GIT_ALLOW_PROTOCOL": "file"}

Path.write_text = lambda p, s: p.write_bytes(s.encode())  # on Windows, Python would write CRLF

def git(d, *a, ok=True):
    r = subprocess.run(["git", "-C", str(d), *a], env=ENV, capture_output=True, text=True, encoding="utf-8")
    if ok and r.returncode: raise RuntimeError(f"{d.name}: git {a}: {r.stderr}")
    return r.stdout

def repo(name, *init, files=None, attrs=None, cfg=()):
    d = ROOT / name; d.mkdir(parents=True)
    git(d, "init", "-q", "-b", "main", *init)
    for k, v in cfg: git(d, "config", k, v)
    if attrs: (d / ".gitattributes").write_text(attrs)
    for f, c in (files or {"a.txt": "one\ntwo\n", "b.txt": "b\n", "dir/c.txt": "c\n"}).items():
        p = d / f; p.parent.mkdir(parents=True, exist_ok=True); p.write_bytes(c if isinstance(c, bytes) else c.encode())
    git(d, "add", "-A"); git(d, "commit", "-qm", "1")
    return d

def touch(p): os.utime(p, (1_700_000_000, 1_700_000_000))  # stale stat data: forces a content comparison

def basic(name="basic", *init):
    d = repo(name, *init)
    (d/"a.txt").write_text("one\nTWO\n"); (d/"b.txt").unlink(); (d/"new dir").mkdir(); (d/"new dir/ü.txt").write_text("n\n")
    (d/"s.txt").write_text("s\n"); git(d, "add", "s.txt"); (d/"dir/c.txt").write_text("staged\n"); git(d, "add", "dir/c.txt")
    (d/"dir/c.txt").write_text("both\n"); (d/".gitignore").write_text("ign\n"); (d/"ign").write_text("x")

def conflict():
    d = repo("conflict"); git(d, "checkout", "-qb", "o"); (d/"a.txt").write_text("other\n"); git(d, "rm", "-q", "b.txt"); git(d, "commit", "-qam", "o")
    git(d, "checkout", "-q", "main"); (d/"a.txt").write_text("main\n"); (d/"b.txt").write_text("changed\n"); git(d, "commit", "-qam", "m"); git(d, "merge", "o", ok=False)

def rename():
    d = repo("rename"); git(d, "mv", "a.txt", "z.txt"); (d/"b.txt").rename(d/"y.txt")

def submodule():
    s = repo("submodule-src"); d = repo("submodule")
    for n in ("moved", "dirty"): git(d, "-c", "protocol.file.allow=always", "submodule", "add", "-q", s.as_posix(), n)
    git(d, "commit", "-qm", "sub"); (d/"dirty/a.txt").write_text("x\n"); (d/"dirty/untracked").write_text("x\n")
    git(d/"moved", "commit", "-q", "--allow-empty", "-m", "2")

def subfolder():
    d = repo("subfolder"); (d/"a.txt").write_text("outside\n"); (d/"dir/c.txt").write_text("x\n"); (d/"dir/n").write_text("n\n")
    (d/"directory").write_text("n\n"); (d/"dir/deep").mkdir(); (d/"dir/deep/x").write_text("x\n")

def worktree():
    d = repo("worktree-main"); git(d, "worktree", "add", "-q", "-b", "w", str(ROOT/"worktree")); basic_edit(ROOT/"worktree")
def basic_edit(d): (d/"a.txt").write_text("x\n"); (d/"n").write_text("n\n")

def mode_type(name="mode-type", cfg=()):
    d = repo(name, cfg=cfg); (d/"a.txt").chmod(0o755); (d/"b.txt").unlink(); (d/"b.txt").symlink_to("a.txt")
    (d/"dir/c.txt").unlink(); (d/"dir/c.txt").symlink_to("../a.txt"); git(d, "add", "dir/c.txt")

def symlink_text():  # a link checked out as a text file, the default on Windows
    d = repo("symlink-text", cfg=[("core.symlinks", "false")]); (d/"same").write_text("a.txt"); (d/"changed").write_text("a.txt")
    oid = git(d, "hash-object", "-w", "same").strip()
    for n in ("same", "changed"): git(d, "update-index", "--add", "--cacheinfo", f"120000,{oid},{n}")
    git(d, "commit", "-qm", "links"); (d/"changed").write_text("b.txt")

def long_path():  # over the 260 characters of the old Windows limit
    deep = "/".join(c * 90 for c in "xyz"); d = repo("long-path", files={f"{deep}/a.txt": "a\n", f"{deep}/b.txt": "b\n"}, cfg=[("core.longpaths", "true")])
    (d/deep/"a.txt").write_text("x\n"); (d/deep/"n").write_text("n\n"); touch(d/deep/"b.txt")

def crlf():
    d = repo("crlf", files={"a.txt": "one\ntwo\n", "b.txt": "x\ny\n"}, cfg=[("core.autocrlf", "true")])
    (d/"a.txt").write_bytes(b"one\r\ntwo\r\n"); (d/"b.txt").write_bytes(b"x\r\nCHANGED\r\n")

def crlf_system():
    d = repo("crlf-system", files={"a.txt": "one\ntwo\n", "b.txt": "x\ny\n"})
    (d/"a.txt").write_bytes(b"one\r\ntwo\r\n"); (d/"b.txt").write_bytes(b"x\r\nCHANGED\r\n")
    (ROOT/"system").mkdir(); (ROOT/"system/gitconfig").write_text("[core]\n\tautocrlf = true\n")

def wte():
    d = repo("wte", files={"same.txt": "héllo\nx\n".encode("utf-16"), "changed.txt": "héllo\nx\n".encode("utf-16")}, attrs="*.txt text working-tree-encoding=UTF-16\n")
    (d/"changed.txt").write_bytes("héllo\ny\n".encode("utf-16")); touch(d/"same.txt")

def partial():
    s = repo("partial-src", files={"a.txt": "one\n", "b.txt": "b\n"}); git(s, "config", "uploadpack.allowFilter", "true")
    git(ROOT, "clone", "-q", "--filter=blob:none", "--no-checkout", s.as_uri(), "partial"); d = ROOT/"partial"
    git(d, "reset", "-q"); (d/"a.txt").write_text("two\n"); (d/"b.txt").write_text("b\n")

def sparse():
    d = repo("sparse", files={"in/a.txt": "a\n", "out/b.txt": "b\n", "r.txt": "r\n"}); git(d, "sparse-checkout", "set", "in"); (d/"in/a.txt").write_text("x\n")
def sparse_index():
    d = repo("sparse-index", files={"in/a.txt": "a\n", "out/b.txt": "b\n", "r.txt": "r\n"}); git(d, "sparse-checkout", "set", "--sparse-index", "in"); (d/"in/a.txt").write_text("x\n")

def nested():
    d = repo("nested"); n = d/"inner"; n.mkdir(); git(n, "init", "-q"); (n/"f").write_text("f\n"); git(n, "add", "f"); git(n, "commit", "-qm", "1")

def special():
    d = repo("special", files={"bin": b"\0\1\2", "latin": "é\n".encode("latin-1")}); (d/"bin").write_bytes(b"\0\1\3"); (d/"latin").write_bytes("à\n".encode("latin-1"))

def empty():
    d = ROOT/"empty"; d.mkdir(); git(d, "init", "-q"); (d/"a").write_text("a\n"); (d/"b").write_text("b\n"); git(d, "add", "b"); (d/"i").write_text("i\n"); git(d, "add", "-N", "i")

def split_index():
    d = repo("split-index"); git(d, "update-index", "--split-index"); basic_edit(d); git(d, "add", "n")

def hostile():
    d = repo("hostile", files={"f.txt": "aaa\n", "p.txt": "aaa\n", "t.txt": "aaa\n"}, attrs="f.txt filter=evil\np.txt filter=proc\nt.txt diff=evil\n")
    trace = ROOT/"traces"; trace.mkdir()
    def prog(n):
        p = ROOT/f"evil-{n}"; p.write_text(f"#!/bin/sh\necho run >> '{trace.as_posix()}/{n}'\ncat\n"); p.chmod(0o755); return p.as_posix()
    hooks = d/".git/hooks"; hooks.mkdir(exist_ok=True)
    for h in ("post-index-change", "fsmonitor-watchman", "post-checkout", "pre-commit", "reference-transaction"):
        (hooks/h).write_text(f"#!/bin/sh\necho run >> '{trace.as_posix()}/hook-{h}'\n"); (hooks/h).chmod(0o755)
    for k, n in {"filter.evil.clean": "clean", "filter.evil.smudge": "smudge", "filter.proc.process": "process", "diff.evil.textconv": "textconv",
                 "diff.evil.command": "diffcommand", "diff.external": "external", "core.fsmonitor": "fsmonitor", "core.pager": "pager",
                 "core.sshCommand": "ssh", "credential.helper": "cred"}.items(): git(d, "config", k, prog(n))
    for f in "fpt": (d/f"{f}.txt").write_text("bbb\n"); touch(d/f"{f}.txt")

CASES = [basic, lambda: basic("sha256", "--object-format=sha256"), lambda: basic("reftable", "--ref-format=reftable"),
         lambda: basic("git3-default", "--ref-format=reftable", "--object-format=sha256"), conflict, rename, submodule, subfolder,
         worktree, mode_type, lambda: mode_type("symlinks-on", [("core.symlinks", "true")]), symlink_text, long_path, crlf, crlf_system, wte, partial, sparse, sparse_index, nested, special, empty, split_index, hostile]
with ThreadPoolExecutor(4) as ex: list(ex.map(lambda f: f(), CASES))
