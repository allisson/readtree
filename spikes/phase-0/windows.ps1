# gpui and core run on a GitHub runner, which has no GPU: Windows draws on the CPU (WARP). Read the times as "works", not as speed.
# package builds a folder that runs notebook on any Windows 10 or 11 PC, with nothing to install. notebook must work in PowerShell 5.1.
param([ValidateSet('gpui', 'core', 'git', 'package', 'notebook')] $part)
$ErrorActionPreference = 'Stop'
$PSNativeCommandUseErrorActionPreference = $true
$out = (New-Item -ItemType Directory -Force out).FullName

# Starts a program, stops it after $secs and prints what it wrote. $during runs twice a second while it is open.
function Run($name, $exe, $argList, $vars, $secs, $during) {
  foreach ($k in 'MODE', 'ONLY', 'SECS', 'SHOTS', 'DOCS') { [Environment]::SetEnvironmentVariable($k, $vars[$k]) }
  $options = @{ FilePath = $exe; PassThru = $true; NoNewWindow = $true; RedirectStandardOutput = "$out/$name.txt"; RedirectStandardError = "$out/$name.err.txt" }
  if ($argList) { $options.ArgumentList = $argList }
  $p = Start-Process @options
  $null = $p.Handle # without this, ExitCode is empty
  $end = (Get-Date).AddSeconds($secs)
  while (-not $p.HasExited -and (Get-Date) -lt $end) { if ($during) { & $during $p }; Start-Sleep -Milliseconds 500 }
  $state = if ($p.HasExited) { "exit $($p.ExitCode)" } else { $p.Kill(); $p.WaitForExit(); "stopped after $secs s" }
  Write-Host "== $name ($state)"
  Get-Content "$out/$name.txt", "$out/$name.err.txt" -TotalCount 60 | ForEach-Object { $_.Substring(0, [Math]::Min(900, $_.Length)) } | Write-Host
}

function Watch-Connections($bench) {
  $script:net = @(); $script:memory = ''
  Run 'connections' $bench $null @{ SECS = '10' } 40 {
    param($p)
    $script:net += Get-NetTCPConnection -OwningProcess $p.Id -ErrorAction SilentlyContinue | ForEach-Object { "tcp $($_.RemoteAddress):$($_.RemotePort)" }
    $script:net += Get-NetUDPEndpoint -OwningProcess $p.Id -ErrorAction SilentlyContinue | ForEach-Object { "udp $($_.LocalPort)" }
    $p.Refresh(); if (-not $p.HasExited) { $script:memory = "private $([int]($p.PrivateMemorySize64 / 1MB)) MB, working set $([int]($p.WorkingSet64 / 1MB)) MB" }
  }
  Write-Host "memory: $memory"; Write-Host "connections: $(if ($net) { ($net | Sort-Object -Unique) -join ', ' } else { 'none' })"
}

if ($part -eq 'gpui') {
  Get-CimInstance Win32_VideoController | ForEach-Object { Write-Host "video: $($_.Name)" }
  Push-Location gpui
  cargo build --release; Copy-Item target/release/phase0-gpui.exe "$out/../gpui-bench.exe"
  cargo build --release --features shots; Copy-Item target/release/phase0-gpui.exe "$out/../gpui-shots.exe"
  Pop-Location
  $bench = Resolve-Path gpui-bench.exe
  foreach ($i in 1..3) { Run "empty-$i" $bench $null @{ SECS = '2' } 30 }

  Watch-Connections $bench

  foreach ($only in 'diff', '1mb', '5mb', 'one-line-plain', 'one-line-colors') { Run "bench-$only" $bench $null @{ MODE = 'bench'; ONLY = $only } 90 }
  Run 'shots' (Resolve-Path gpui-shots.exe) $null @{ MODE = 'shots'; SHOTS = $out } 90
}

if ($part -eq 'core') {
  Push-Location core; cargo build --release; Pop-Location
  $core = Resolve-Path core/target/release/phase0-core.exe
  # The same repository and commit as the other systems, see docs/phase-0.md.
  git init -q rust; Push-Location rust
  git config core.longpaths true
  git fetch -q --depth 1 https://github.com/rust-lang/rust 9431e4e320dee2ca9b1ddc393113a8d41d673ad5; git checkout -q FETCH_HEAD
  Add-Content README.md 'changed'; Set-Content new.txt 'new'
  Write-Host '== git status'; git --no-optional-locks status --porcelain=v2 --no-renames --untracked-files=all --ignore-submodules=dirty
  $index = (Get-FileHash .git/index).Hash
  foreach ($lib in 'gix', 'git2') { foreach ($i in 1..3) { Run "status-$lib-$i" $core @('status', $lib, '.') @{} 60 } }
  Write-Host "index unchanged: $($index -eq (Get-FileHash .git/index).Hash)"
  foreach ($i in 1..3) {
    Run "search-$i" $core @('search', 'grep', '.', 'HashMap') @{} 60
  }
  $script:step = 0
  Run 'watch' $core @('watch', '.', '12') @{} 40 {
    $script:step++
    if ($step -eq 6) { Get-ChildItem library -Recurse -File | Select-Object -First 2000 | ForEach-Object { $null = [IO.File]::ReadAllBytes($_.FullName) } } # reading must cause no event
    if ($step -eq 10) { Set-Content library/zz.txt 'x' }
    if ($step -eq 12) { Remove-Item library/zz.txt }
  }
  Pop-Location
}

if ($part -eq 'git') {
  $env:PYTHONUTF8 = '1'; $env:PYTHONUNBUFFERED = '1'
  Push-Location core; cargo build --release; Pop-Location
  git --version; python --version
  $fixtures = "$env:RUNNER_TEMP/fixtures"
  python fixtures.py $fixtures
  python check.py (Resolve-Path core/target/release/phase0-core.exe).Path $fixtures | Tee-Object "$out/check.txt"
  foreach ($n in 'mode-type', 'symlinks-on') { Write-Host "== $n"; git -C "$fixtures/$n" config --local --list; Get-ChildItem "$fixtures/$n" | Format-Table Mode, Name, Target }
}

if ($part -eq 'package') {
  $env:RUSTFLAGS = '-C target-feature=+crt-static' # a new PC may not have the Visual C++ runtime
  Push-Location gpui; cargo build --release; Pop-Location
  Copy-Item gpui/target/release/phase0-gpui.exe, windows.ps1 $out
  Copy-Item markdown $out -Recurse
  Set-Content "$out/test.cmd" -Encoding ascii -Value '@cd /d "%~dp0"', '@powershell -NoProfile -ExecutionPolicy Bypass -Command "& .\windows.ps1 notebook *>&1 | Tee-Object results.txt"', '@pause'
  Push-Location $out; cmd /c 'test.cmd < nul'; Pop-Location # proves that the package runs, before anyone downloads it
  if (-not (Select-String -Quiet 'markdown \(exit 0\)' "$out/results.txt")) { throw 'the package did not finish its tests' }
  if (Select-String -Quiet '"name":"markdown","kb":\d+,"open":\d{5,}\.' "$out/results.txt") { throw 'the Markdown file took over 10 s to open: it may be waiting for the network' }
  Remove-Item "$out/out", "$out/results.txt" -Recurse
}

if ($part -eq 'notebook') {
  $os = Get-CimInstance Win32_OperatingSystem
  Write-Host "system: $($os.Caption) $($os.Version), $([int]($os.TotalVisibleMemorySize / 1MB)) GB, $((Get-CimInstance Win32_Processor | Select-Object -First 1).Name)"
  Get-CimInstance Win32_VideoController | ForEach-Object { Write-Host "video: $($_.Name), driver $($_.DriverVersion), $($_.CurrentHorizontalResolution)x$($_.CurrentVerticalResolution) at $($_.CurrentRefreshRate) Hz" }
  $bench = Resolve-Path phase0-gpui.exe
  foreach ($i in 1..3) { Run "empty-$i" $bench $null @{ SECS = '2' } 30 }
  Watch-Connections $bench
  foreach ($only in 'diff', '1mb', '5mb', 'one-line-colors') { Run "bench-$only" $bench $null @{ MODE = 'bench'; ONLY = $only } 90 }
  Run 'markdown' $bench $null @{ MODE = 'markdown'; DOCS = 'markdown:README.md' } 60
  Write-Host 'Now scroll the window by hand, then close it.'
  Run 'by-hand' $bench $null @{ MODE = 'try' } $(if ($env:CI) { 10 } else { 600 })
}
