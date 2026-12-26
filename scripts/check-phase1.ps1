# Run from the project root after fetching the pinned dependencies.
param([switch]$SkipBuild)
$ErrorActionPreference = 'Stop'
Set-Location (Split-Path -Parent $PSScriptRoot)
if (Test-Path .tools/cargo/bin/cargo.exe) {
    $env:RUSTUP_HOME = "$PWD\.tools\rustup"
    $env:CARGO_HOME = "$PWD\.tools\cargo"
    $env:Path = "$env:CARGO_HOME\bin;$env:Path"
}
$env:CARGO_TARGET_DIR = "$PWD\artifacts\phase1-target"
$env:CARGO_PROFILE_DEV_DEBUG = '0'
$env:PYTHONUTF8 = '1'
$env:CARGO_NET_OFFLINE = 'true'
$out = "$PWD\artifacts\phase1"
New-Item -ItemType Directory -Path $out -Force | Out-Null
$env:WEBVIEW2_BROWSER_EXECUTABLE_FOLDER = "$out\no-browser"
$manifest = 'native/phase1/Cargo.toml'
if (!$SkipBuild) {
    cargo build --locked --offline --manifest-path $manifest -j 4
    if ($LASTEXITCODE) { throw 'Rust compilation failed' }
    cargo test --locked --offline --manifest-path $manifest -j 4
    if ($LASTEXITCODE) { throw 'Rust tests failed' }
    $tree = cargo tree --locked --offline --manifest-path $manifest --prefix none
    if ($LASTEXITCODE -or ($tree -match '^(tauri|webview2-com|wry) ')) { throw 'Check dependencies' }
}
$dump = Get-Command dumpbin.exe -ErrorAction SilentlyContinue | Select-Object -ExpandProperty Source -First 1
if (!$dump) {
    $dump = Get-ChildItem .tools/vs/VC/Tools/MSVC/*/bin/Hostx64/x64/dumpbin.exe -ErrorAction SilentlyContinue | Select-Object -ExpandProperty FullName -First 1
}
foreach ($name in 'inkdown-probes','render') {
    $exe = "$env:CARGO_TARGET_DIR\debug\$name.exe"
    if ($dump) {
        $dlls = & $dump /dependents $exe
        if ($LASTEXITCODE -or ($dlls -match 'WebView2|msedge')) { throw 'Check PE imports' }
        $dlls | Set-Content "$out\$name-imports.txt"
    } else { Write-Warning 'dumpbin unavailable. PE import check skipped.' }
    $proc = Start-Process -FilePath $exe -WindowStyle Hidden -PassThru -RedirectStandardOutput "$out\$name.txt" -RedirectStandardError "$out\$name.err"
    $null = $proc.Handle
    if (!$proc.WaitForExit(30000)) { $proc.Kill(); throw "$name timed out" }
    $proc.WaitForExit()
    Get-Content "$out\$name.txt" -Encoding utf8
    if ($proc.ExitCode -ne 0) { Get-Content "$out\$name.err"; throw "$name failed (exit $($proc.ExitCode))" }
}
$env:PYTHONPATH = "$out\python;$env:PYTHONPATH"
python native/phase1/verify_pdf.py
if ($LASTEXITCODE) { throw 'PDF validation failed' }
