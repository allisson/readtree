"""macOS: startup, memory and connections of the viewer. Webview processes are not children, so compare pids before and after."""
import subprocess, sys, time, os
B, secs = sys.argv[1], sys.argv[2]
def wk(): return {int(l.split()[0]) for l in subprocess.run("ps -Ao pid,comm | grep WebKit", shell=True, capture_output=True, text=True).stdout.splitlines()}
before = wk()
p = subprocess.Popen([B], env={**os.environ, "SECS": secs}, stdout=subprocess.PIPE, text=True)
end, seen, first = time.time() + float(secs) - 1, set(), True
while time.time() < end:
    pids = [p.pid, *sorted(wk() - before)]
    o = subprocess.run(["lsof", "-nP", "-a", "-i", "-p", ",".join(map(str, pids))], capture_output=True, text=True).stdout
    seen |= {" ".join(l.split()[i] for i in (0, 4, 7, 8)) for l in o.splitlines()[1:]}
    time.sleep(0.2)
print(subprocess.run(["ps", "-o", "pid,rss,%cpu,time,comm", "-p", ",".join(map(str, pids))], capture_output=True, text=True).stdout)
for q in pids:
    r = subprocess.run(["footprint", str(q)], capture_output=True, text=True).stdout
    print(q, next((l.strip() for l in r.splitlines() if "Footprint" in l), "?"))
print("connections:", seen or "none"); print(p.communicate()[0])
