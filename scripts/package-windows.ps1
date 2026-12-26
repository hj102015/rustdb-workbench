# Build the Windows x64 NSIS installer from a staged platform directory.
# Keep this file ASCII-only: Windows PowerShell 5.1 reads a BOM-less .ps1 as ANSI,
# so UTF-8 Chinese text here would be garbled and break the parser.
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
    throw "Cannot read the version from Cargo.toml"
}
if (-not (Test-Path (Join-Path $DistDir "rustdb-workbench.exe"))) {
    throw "$DistDir is missing rustdb-workbench.exe"
}
if (-not (Test-Path (Join-Path $DistDir "jdbc-bridge.jar"))) {
    throw "$DistDir is missing jdbc-bridge.jar"
}

$Makensis = (Get-Command makensis -ErrorAction SilentlyContinue).Source
if (-not $Makensis) {
    $Candidates = @()
    if (${env:ProgramFiles(x86)}) {
        $Candidates += (Join-Path ${env:ProgramFiles(x86)} "NSIS\Bin\makensis.exe")
    }
    if ($env:ProgramFiles) {
        $Candidates += (Join-Path $env:ProgramFiles "NSIS\Bin\makensis.exe")
    }
    $Candidates += "C:\ProgramData\chocolatey\bin\makensis.exe"
    $Makensis = $Candidates | Where-Object { $_ -and (Test-Path $_) } | Select-Object -First 1
}
if (-not $Makensis) {
    throw "NSIS makensis not found. Install NSIS (choco install nsis -y) first."
}

$Output = Join-Path $Root "dist\RustDBWorkbench-$Version-windows-x64-setup.exe"
& $Makensis /V3 "-DAPP_DIR=$DistDir" "-DVERSION=$Version" "-DOUT_FILE=$Output" (Join-Path $Root "packaging\installer.nsi")
if ($LASTEXITCODE -ne 0) {
    throw "NSIS packaging failed with exit code $LASTEXITCODE"
}
$Package = Get-Item $Output
$Size = [math]::Round($Package.Length / 1MB, 2)
Write-Host "Windows installer: $($Package.FullName) ($Size MB)"
