# Run with PowerShell 7. Rust 1.101, MSVC x64 and a Windows SDK with fxc are required.
[CmdletBinding()]
param(
    [ValidateSet('Dev','Build','Run','Test','Check','Verify','Package','Bench','Ime')]
    [string]$Mode = 'Build',
    [ValidateRange(1,32)]
    [int]$Jobs = 3,
    [switch]$Offline,
    [switch]$SkipBuild,
    [string]$Fixture = ''
)
$ErrorActionPreference = 'Stop'
$priorEnvironment = @{}
foreach ($name in 'RUSTUP_HOME','CARGO_HOME','Path','CARGO_NET_OFFLINE','RUSTUP_TOOLCHAIN','CARGO_TARGET_DIR','CARGO_ENCODED_RUSTFLAGS','CFLAGS_x86_64_pc_windows_msvc','PYTHONUTF8','WEBVIEW2_BROWSER_EXECUTABLE_FOLDER','WEBVIEW2_USER_DATA_FOLDER') {
    $priorEnvironment[$name] = [Environment]::GetEnvironmentVariable($name,'Process')
}
Push-Location -LiteralPath (Split-Path -Parent $PSScriptRoot)
try {
    if (Test-Path -LiteralPath '.tools/cargo/bin/cargo.exe') {
        $env:RUSTUP_HOME = "$PWD\.tools\rustup"
        $env:CARGO_HOME = "$PWD\.tools\cargo"
        $env:Path = "$env:CARGO_HOME\bin;$env:Path"
    }
    $manifest = 'native/Cargo.toml'
    $target = 'x86_64-pc-windows-msvc'
    $env:RUSTUP_TOOLCHAIN = '1.101.0'
    $env:PYTHONUTF8 = '1'
    if ($Offline) { $env:CARGO_NET_OFFLINE = 'true' }
    $out = "$PWD\artifacts\native"
    New-Item -ItemType Directory -Path $out -Force | Out-Null
    function Invoke-NativeCargo {
        & cargo $args
        if ($LASTEXITCODE) { throw "Cargo failed ($LASTEXITCODE)" }
    }
    function Invoke-NativeCheck {
        & python $args
        if ($LASTEXITCODE) { throw "$($args[0]) failed ($LASTEXITCODE)" }
    }
    $common = @('--locked','--manifest-path',$manifest,'-j',"$Jobs")
    if ($Mode -in @('Dev','Test','Check')) {
        $env:CARGO_TARGET_DIR = "$PWD\artifacts\native-target"
        $bin = "$env:CARGO_TARGET_DIR\debug"
        if ($Mode -eq 'Check') {
            Invoke-NativeCargo fmt --all --manifest-path $manifest '--' --check
            Invoke-NativeCargo clippy --workspace --all-targets @common '--' -D warnings
            return
        }
        if ($Mode -eq 'Test') {
            Invoke-NativeCargo test --workspace @common
            return
        }
        if (!$SkipBuild) { Invoke-NativeCargo build --workspace @common }
    } else {
        $env:CARGO_TARGET_DIR = "$PWD\artifacts\native-static"
        # File names embedded in Rust panic locations and C debug assertions
        # must not disclose a developer's Windows profile in public downloads.
        $cargoRoot = if ($env:CARGO_HOME) { $env:CARGO_HOME } else { Join-Path $HOME '.cargo' }
        $env:CARGO_ENCODED_RUSTFLAGS = @(
            '-Ctarget-feature=+crt-static'
            "--remap-path-prefix=$PWD=inkdown"
            "--remap-path-prefix=$cargoRoot=cargo"
        ) -join [char]31
        $env:CFLAGS_x86_64_pc_windows_msvc = "$env:CFLAGS_x86_64_pc_windows_msvc -DNDEBUG".Trim()
        $bin = "$env:CARGO_TARGET_DIR\$target\release"
        if (!$SkipBuild) { Invoke-NativeCargo build --release --workspace --target $target @common }
    }
    $app = Join-Path $bin 'inkdown-native.exe'
    $worker = Join-Path $bin 'inkdown-typeset.exe'
    if (!(Test-Path -LiteralPath $app) -or !(Test-Path -LiteralPath $worker)) { throw "Build missing under $bin" }
    switch ($Mode) {
        'Build' { Get-Item -LiteralPath $app,$worker | Select-Object FullName,Length }
        'Run' { & $app }
        'Dev' { & $app }
        'Package' { Invoke-NativeCheck scripts/native-package.py $bin }
        'Verify' {
            $env:WEBVIEW2_BROWSER_EXECUTABLE_FOLDER = "$out\no-browser"
            $env:WEBVIEW2_USER_DATA_FOLDER = "$out\no-webview-profile"
            Invoke-NativeCheck scripts/check-native-ui.py $app
            Invoke-NativeCheck scripts/check-native-workflows.py $app
            Invoke-NativeCheck scripts/check-native-workflows.py $app features
            Invoke-NativeCheck scripts/check-native-restart.py $app
            Invoke-NativeCheck scripts/check-native-events.py $app
            Invoke-NativeCheck scripts/check-native-launch.py $app
            Invoke-NativeCheck scripts/check-native-saving.py $app
            Invoke-NativeCheck scripts/check-native-reconnect.py $app
            Invoke-NativeCheck scripts/check-typeset.py $worker
        }
        'Bench' {
            if (!$Fixture) { $Fixture = "$out\benchmark-notes" }
            if (!(Test-Path -LiteralPath $Fixture)) {
                Invoke-NativeCheck scripts/benchmark-native.py --fixtures $Fixture
            }
            Invoke-NativeCheck scripts/benchmark-native.py $app $Fixture
            Invoke-NativeCheck scripts/benchmark-native-compositor.py
            Invoke-NativeCargo build --release --target $target -p inkdown-core --example index_benchmark @common
            & "$bin\examples\index_benchmark.exe" $Fixture > "$out\optimized-index.json"
            if ($LASTEXITCODE) { throw 'Search benchmark failed' }
            Get-Content -LiteralPath "$out\optimized-index.json"
        }
        'Ime' { & ./scripts/verify-native-windows.ps1 -Application $app -InteractiveIme }
    }
} finally {
    foreach ($name in $priorEnvironment.Keys) {
        [Environment]::SetEnvironmentVariable($name,$priorEnvironment[$name],'Process')
    }
    Pop-Location
}
