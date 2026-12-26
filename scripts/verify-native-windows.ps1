#Requires -Version 5.1
# Self-contained offline acceptance on a Windows x64 test machine.
# This script never changes network settings, installed runtimes or user associations.
[CmdletBinding()]
param(
    [string]$Application = '',
    [string]$OutputDirectory = '',
    [switch]$RequireIsolated,
    [switch]$CheckRegistration,
    [switch]$LaunchOnly,
    [switch]$InteractiveIme
)
$ErrorActionPreference = 'Stop'
if (!$Application) {
    $Application = Join-Path $PSScriptRoot 'Inkdown-Native-1.0.0-rc.1-x64\inkdown-native.exe'
}
$app = (Get-Item -LiteralPath $Application).FullName
$worker = Join-Path (Split-Path $app -Parent) 'inkdown-typeset.exe'
if (!(Test-Path -LiteralPath $worker -PathType Leaf)) { throw 'Missing inkdown-typeset.exe' }
if (![Environment]::Is64BitOperatingSystem) { throw 'Windows x64 required' }
$runtimeFiles = @()
foreach ($base in @(${env:ProgramFiles(x86)},$env:ProgramFiles,$env:LOCALAPPDATA)) {
    if (!$base) { continue }
    $tree = Join-Path $base 'Microsoft\EdgeWebView\Application'
    if (Test-Path -LiteralPath $tree) {
        $runtimeFiles += @(Get-ChildItem -LiteralPath $tree -Recurse -File -Filter 'msedgewebview2.exe' | Select-Object -ExpandProperty FullName)
    }
}
$network = [System.Net.NetworkInformation.NetworkInterface]::GetIsNetworkAvailable()
if ($RequireIsolated -and ($network -or $runtimeFiles.Count)) {
    throw 'This machine cannot supply the offline, no-runtime acceptance environment. No system setting was changed.'
}
if (!$OutputDirectory) { $OutputDirectory = Join-Path $env:TEMP 'Inkdown-native-checks' }
$baseDir = Join-Path $OutputDirectory ("run-" + [Guid]::NewGuid().ToString('N'))
$baseDir = (New-Item -ItemType Directory -Path $baseDir -Force).FullName
Write-Output "报告目录 $baseDir"
$report = [ordered]@{
    Windows = [Environment]::OSVersion.VersionString
    NetworkAdapterAvailable = $network
    TypicalWebView2PathsFound = $runtimeFiles.Count
    Application = $app
    Tests = @()
}
function Invoke-InkdownSelfCheck([string]$Scenario) {
    $dir = Join-Path $baseDir ("test-" + [Guid]::NewGuid().ToString('N'))
    New-Item -ItemType Directory -Path $dir | Out-Null
    New-Item -ItemType File -Path (Join-Path $dir 'test-profile') | Out-Null
    $info = New-Object System.Diagnostics.ProcessStartInfo
    $info.FileName = $app
    $info.UseShellExecute = $false
    $info.CreateNoWindow = $true
    $info.WorkingDirectory = $dir
    $info.Arguments = '--inkdown-self-test'
    $info.EnvironmentVariables['INKDOWN_NATIVE_DATA'] = $dir
    $info.EnvironmentVariables['INKDOWN_NATIVE_SCENARIO'] = $Scenario
    $info.EnvironmentVariables['WEBVIEW2_BROWSER_EXECUTABLE_FOLDER'] = Join-Path $dir 'no-webview'
    $info.EnvironmentVariables['WEBVIEW2_USER_DATA_FOLDER'] = Join-Path $dir 'unexpected-webview-profile'
    $timer = [Diagnostics.Stopwatch]::StartNew()
    $proc = [Diagnostics.Process]::Start($info)
    $first = $null
    $modules = @{}
    $stopping = $false
    $observedPreedit = $false
    $chosen = $false
    $cancelStarted = $false
    $cancelled = $false
    try {
        while (!$proc.HasExited) {
            if ($timer.Elapsed.TotalSeconds -gt 150) { throw "Timeout $Scenario" }
            if (($Scenario -eq 'launch') -and !$stopping) {
                if ([IO.File]::Exists((Join-Path $dir 'first-frame'))) {
                    $first = $timer.Elapsed.TotalMilliseconds
                    $stopping = $true
                } else {
                    Start-Sleep -Milliseconds 3
                    continue
                }
            }
            try {
                $proc.Refresh()
                foreach ($m in $proc.Modules) { $modules[$m.ModuleName] = 1 }
            } catch { if (!$proc.HasExited) { throw } }
            if ($Scenario -eq 'ime' -and !$stopping) {
                $json = Join-Path $dir 'state.json'
                if (Test-Path -LiteralPath $json) {
                    $snap = Get-Content -LiteralPath $json -Encoding UTF8 -Raw | ConvertFrom-Json
                    if ($snap.composing) {
                        $observedPreedit = $true
                        if ($chosen) { $cancelStarted = $true }
                    } elseif ($observedPreedit -and $snap.text -eq '🙂 中文') {
                        $chosen = $true
                        if ($cancelStarted) { $cancelled = $true; $stopping = $true }
                    }
                }
            }
            if ($stopping -and !(Test-Path -LiteralPath (Join-Path $dir 'done'))) {
                New-Item -ItemType File -Path (Join-Path $dir 'done') | Out-Null
            }
            Start-Sleep -Milliseconds 75
        }
        $proc.WaitForExit()
        $bad = @($modules.Keys | Where-Object { $_ -match 'webview2|msedge|libcef' })
        $modules.Keys | Sort-Object | Set-Content -LiteralPath (Join-Path $dir 'modules.txt') -Encoding UTF8
        foreach ($file in @('failed.txt','panic.log','startup-error.txt','timeout','unexpected-webview-profile')) {
            if (Test-Path -LiteralPath (Join-Path $dir $file)) { throw "Check $dir\$file" }
        }
        if ($proc.ExitCode -ne 0 -or $bad.Count -or !$modules.Count) { throw "Process verification failed $dir" }
        if ($Scenario -in @('workflow','features') -and !(Test-Path -LiteralPath (Join-Path $dir 'passed'))) {
            throw "No completion marker $dir"
        }
        if ($Scenario -eq 'launch' -and !$first) { throw "No first frame $dir" }
        if ($Scenario -eq 'ime' -and (!$observedPreedit -or !$chosen -or !$cancelled)) {
            throw '未完整观察到输入、提交和取消。'
        }
        $report.Tests += [ordered]@{
            Scenario=$Scenario
            Profile=$dir
            FirstFrameMs=$first
            LoadedModules=$modules.Count
            BrowserModules=$bad
        }
        Write-Output "通过 $Scenario $first"
    } finally {
        if (!$proc.HasExited) {
            [IO.File]::WriteAllText((Join-Path $dir 'done'),'')
            if (!$proc.WaitForExit(4500)) { $proc.Kill(); $proc.WaitForExit() }
        }
        $proc.Dispose()
    }
}
if ($InteractiveIme) {
    Write-Output '请点击专用编辑窗口，在表情和空格后用微软拼音输入 zhongwen，观察候选框是否紧跟光标，选择「中文」。再输入 nihao 并按 Esc 取消。'
    Invoke-InkdownSelfCheck 'ime'
    $report['CandidateFollowedCaret'] = (Read-Host '候选框是否紧跟输入光标，无遮挡且无重复字符？请输入 yes 或 no') -eq 'yes'
} else {
    Invoke-InkdownSelfCheck 'launch'
    if (!$LaunchOnly) {
        Invoke-InkdownSelfCheck 'workflow'
        Invoke-InkdownSelfCheck 'features'
    }
}
if ($CheckRegistration) {
    $commandKey = 'HKCU:\Software\Classes\Inkdown.Native.Markdown\shell\open\command'
    $registered = (Get-Item -LiteralPath $commandKey).GetValue('')
    if ($registered -ne ('"' + $app + '" "%1"')) { throw 'Unexpected Open With command' }
    foreach ($ext in @('md','markdown','mdown')) {
        $key = Get-Item -LiteralPath "HKCU:\Software\Classes\.$ext\OpenWithProgids"
        if ($key.GetValueNames() -notcontains 'Inkdown.Native.Markdown') { throw "Missing extension registration $ext" }
    }
    $report['OpenWithVerified'] = $true
}
$report['AppSha256'] = (Get-FileHash -LiteralPath $app -Algorithm SHA256).Hash
$report['WorkerSha256'] = (Get-FileHash -LiteralPath $worker -Algorithm SHA256).Hash
$report | ConvertTo-Json -Depth 6 | Set-Content -LiteralPath (Join-Path $baseDir 'report.json') -Encoding UTF8
if ($InteractiveIme -and !$report.CandidateFollowedCaret) { throw '候选窗目视检查未通过。' }
