#!/bin/bash
# Runs inside the Linux container. Expects /w with the sources, the builds in /w/tc and /w/tv and a large clone in /w/rust.
B=/w/tc/release/phase0-core; V=/w/tv/release/phase0-viewer; O=/w/out; mkdir -p $O
export WEBKIT_DISABLE_SANDBOX_THIS_IS_DANGEROUS=1 # only because the container runs as root
case $1 in
core)
  rm -rf /w/fix; python3 /w/phase-0/fixtures.py /w/fix && python3 /w/phase-0/check.py $B /w/fix > $O/check.txt 2>&1
  grep -E -A2 'DIFF|WROTE|hostile' $O/check.txt | grep -E 'gix|hostile|WROTE' | cut -c1-150; echo "gix ok: $(grep -c 'gix .*ok ' $O/check.txt) git2 ok: $(grep -c 'git2 .*ok ' $O/check.txt) wrote: $(grep -c WROTE $O/check.txt)"
  echo '== other owner (repository of uid 1000, run as uid 1001)'; chown -R 1000 /w/fix/basic
  for l in gix git2; do echo "$l: $(setpriv --reuid 1001 --clear-groups env HOME=/tmp $B status $l /w/fix/basic 2>&1 | grep -vc ms=) lines"; done
  setpriv --reuid 1001 --clear-groups env HOME=/tmp git -C /w/fix/basic status 2>&1 | head -1 ;;
perf)
  cd /w/rust; for i in 1 2 3; do for l in gix git2; do echo "$l $($B status $l . 2>&1 | tr '\n' ' ')"; done; done
  for i in 1 2 3; do $B search grep . HashMap 2>/dev/null; done ;;
watch)
  cd /w/rust; echo "dirs: $(find . -type d | wc -l)"; $B watch . 6 > $O/watch.txt 2>&1 & sleep 3; echo x > library/zz; sleep 1; rm library/zz; wait; cut -c1-130 $O/watch.txt | head -5; tail -2 $O/watch.txt
  echo '== with a limit of 1000 watches'; unshare -Ur sh -c "echo 1000 > /proc/sys/user/max_inotify_watches; $B watch . 2" 2>&1 | cut -c1-250 | head -5 ;;
app)
  for i in 1 2 3; do SECS=2 xvfb-run -a $V 2>/dev/null | grep -o 'ready_ms=[0-9]*'; done
  echo '== connections, 10 s'; SECS=10 timeout -k 2 25 xvfb-run -a strace -f -qq -e trace=connect,sendto -o $O/strace.txt $V > $O/app.txt 2>&1 &
  sleep 8; ps -eo rss,comm | grep -E 'phase0|WebKit'; for p in $(pgrep -f 'phase0-viewer|WebKit' ); do [ -r /proc/$p/smaps_rollup ] && echo "$(cat /proc/$p/comm) PSS $(awk '/^Pss:/{print $2}' /proc/$p/smaps_rollup) KB"; done | grep -E 'phase0|WebKit'; wait
  echo "connect calls: $(grep -c 'connect(' $O/strace.txt); internet: $(grep -c 'AF_INET' $O/strace.txt)"; grep AF_INET $O/strace.txt | head -5 | cut -c1-160 ;;
bench) MODE=bench timeout 100 xvfb-run -a -s '-screen 0 1280x900x24' $V 2>/dev/null | tee $O/bench.txt | cut -c1-300 ;;
gpui) # The container has no GPU: llvmpipe draws on the CPU, so only read these as "works" and not as speed.
  G=/w/gpui-bench; export RUST_LOG=info
  for i in 1 2 3; do SECS=2 timeout -k 2 20 xvfb-run -a -s '-screen 0 1500x1000x24' $G 2>$O/gpui-x11.log | grep -o 'ready_ms=[0-9]*'; done
  grep -hi 'selected gpu\|error\|panic' $O/gpui-x11.log | cut -c1-200 | head -5
  echo '== without Vulkan'; SECS=2 VK_DRIVER_FILES=/none VK_ICD_FILENAMES=/none timeout -k 2 20 xvfb-run -a -s '-screen 0 1500x1000x24' $G 2>&1 | grep -i 'ready_ms\|selected gpu\|error\|panic' | cut -c1-200 | head -5
  echo '== Wayland (weston inside Xvfb, because its headless mode has no keyboard or mouse)'; export XDG_RUNTIME_DIR=/tmp/xdg; mkdir -p -m 700 $XDG_RUNTIME_DIR
  timeout -k 2 30 xvfb-run -a -s '-screen 0 1500x1000x24' sh -c "weston --backend=x11 --width=1480 --height=960 --socket=wl-t >$O/weston.log 2>&1 & sleep 3; (sleep 3; import -window root $O/gpui-wayland.png) & env -u DISPLAY WAYLAND_DISPLAY=wl-t MODE=bench ONLY=diff-side $G 2>&1 | cut -c1-300; pkill weston"
  echo '== memory and connections, 8 s'; SECS=8 timeout -k 2 25 xvfb-run -a -s '-screen 0 1500x1000x24' strace -f -qq -e trace=connect,sendto -o $O/gpui-strace.txt $G >/dev/null 2>&1 &
  sleep 6; for p in $(pgrep -x gpui-bench); do echo "PSS $(awk '/^Pss:/{print $2}' /proc/$p/smaps_rollup) KB"; done; wait
  echo "connect calls: $(grep -c 'connect(' $O/gpui-strace.txt); internet: $(grep -c AF_INET $O/gpui-strace.txt)" ;;
gpui-bench) # $2 filters by name. Takes a picture of the screen after $3 seconds.
  MODE=bench ONLY=$2 timeout -k 2 55 xvfb-run -a -s '-screen 0 1500x1000x24' sh -c "(sleep ${3:-4}; import -window root $O/gpui-$2.png) & /w/gpui-bench 2>$O/gpui-$2.log; wait" | tee $O/gpui-$2.txt | cut -c1-900 ;;
esac
