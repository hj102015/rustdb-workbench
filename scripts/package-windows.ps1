[CmdletBinding()]
param(
    [Parameter(Mandatory = $true)]
    [string]$DistDir
)

$ErrorActionPreference = "Stop"
$Root = [System.IO.Path]::GetFullPath((Join-Path $PSScriptRoot ".."))
$DistDir = [System.IO.Path]::GetFullPath($DistDir)
$Version = (Select-String -Path (Join-Path $Root "Cargo.toml") -Pattern '^version\s*=\s*"([^"]+)"' |
    Select-Object -First 1).Matches.Groups[1].Value
if (-not $Version) {
    throw "无法从 Cargo.toml 读取版本号"
}
if (-not (Test-Path (Join-Path $DistDir "rustdb-workbench.exe"))) {
    throw "$DistDir 缺少 rustdb-workbench.exe"
}
if (-not (Test-Path (Join-Path $DistDir "jdbc-bridge.jar"))) {
    throw "$DistDir 缺少 jdbc-bridge.jar"
}

$Makensis = (Get-Command makensis -ErrorAction SilentlyContinue).Source
if (-not $Makensis) {
    $Candidates = @(
        (Join-Path ${env:ProgramFiles(x86)} "NSIS\Bin\makensis.exe"),
        (Join-Path $env:ProgramFiles "NSIS\Bin\makensis.exe")
    )
    $Makensis = $Candidates | Where-Object { $_ -and (Test-Path $_) } | Select-Object -First 1
}
if (-not $Makensis) {
    throw "未找到 NSIS makensis。请安装 NSIS，或执行 choco install nsis -y"
}

$Output = Join-Path $Root "dist\RustDBWorkbench-$Version-windows-x64-setup.exe"
& $Makensis /V4 "-DAPP_DIR=$DistDir" "-DVERSION=$Version" "-DOUT_FILE=$Output" (Join-Path $Root "packaging\installer.nsi")
if ($LASTEXITCODE -ne 0) {
    throw "NSIS 打包失败，退出码 $LASTEXITCODE"
}
$Package = Get-Item $Output
Write-Host "已生成 Windows 安装程序: $($Package.FullName) ($([math]::Round($Package.Length / 1MB, 2)) MB)"
