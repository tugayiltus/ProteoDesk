# Tests the check of updates on Windows with a real package: a signed one is taken, a changed one is refused.
# The keys are made here and thrown away. It installs nothing.
param(
    [Parameter(Mandatory)] [string] $Msi,
    [Parameter(Mandatory)] [string] $NewerMsi,
    [Parameter(Mandatory)] [string] $RustVersion
)
Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'
$source = "$PSScriptRoot\..\..\proteodesk\update"
$folder = "$([System.IO.Path]::GetTempPath())update-test-$([guid]::NewGuid())"
$refused = 2

function Invoke-Cargo {
    & cargo "+$RustVersion" @args --manifest-path "$source\Cargo.toml" --target-dir "$folder\target" --release --locked
    if ($LASTEXITCODE -ne 0) { throw "FAIL cargo $args" }
}

function Invoke-Publisher {
    & "$folder\target\release\examples\test_release.exe" @args
    if ($LASTEXITCODE -ne 0) { throw "FAIL test_release $args" }
}

function Get-VersionOf([string] $package) { [regex]::Match((Split-Path $package -Leaf), '\d+\.\d+\.\d+').Value }

# Each device has its own folder for the accepted metadata.
function Invoke-Check([string] $device) {
    $request = @{
        incoming = "$folder\incoming"; state = "$folder\$device"; version = (Get-VersionOf $NewerMsi)
        installed = (Get-VersionOf $Msi); platform = 'windows'; architecture = 'x86_64'; kind = 'msi'
    }
    $answer = $request | ConvertTo-Json | & "$folder\target\release\proteodesk-update.exe"
    @{ Code = $LASTEXITCODE; Answer = "$answer" }
}

function Assert([string] $what, [bool] $good) {
    if (-not $good) { throw "FAIL $what" }
    Write-Host "PASS $what"
}

try {
    Invoke-Cargo build --example test_release
    Invoke-Publisher keys "$folder\keys"
    $env:PROTEODESK_UPDATE_ROOT = "$folder\keys\1.root.json"
    Invoke-Cargo build --bin proteodesk-update

    New-Item -ItemType Directory "$folder\files" | Out-Null
    Copy-Item $NewerMsi "$folder\files"
    @{
        format = 1; product = 'proteodesk'; version = (Get-VersionOf $NewerMsi); channel = 'stable'
        updates_from = (Get-VersionOf $Msi)
        packages = @(@{ platform = 'windows'; architecture = 'x86_64'; kind = 'msi'; file = (Split-Path $NewerMsi -Leaf) })
    } | ConvertTo-Json -Depth 4 | Set-Content -Encoding utf8NoBOM "$folder\files\release-$(Get-VersionOf $NewerMsi).json"
    Invoke-Publisher sign "$folder\keys" "$folder\files" "$folder\incoming"

    $taken = Invoke-Check 'first'
    Assert 'update: the signed package is taken' ($taken.Code -eq 0)
    $checked = $taken.Answer | ConvertFrom-Json
    $hash = (Get-FileHash $NewerMsi).Hash
    Assert 'update: the checked file is the package' ((Get-FileHash $checked.file).Hash -eq $hash)
    Assert 'update: the answer has the checksum of the package' ($checked.sha256 -eq $hash)

    $downloaded = @(Get-ChildItem "$folder\incoming\targets" -Filter '*.msi')
    Assert 'update: one package was downloaded' ($downloaded.Count -eq 1)
    Add-Content $downloaded[0] 'changed'
    $changed = Invoke-Check 'second'
    Assert 'update: the changed package is refused' ($changed.Code -eq $refused -and $changed.Answer -eq '')
    Write-Host 'ALL PASSED'
} finally {
    Remove-Item Env:PROTEODESK_UPDATE_ROOT -ErrorAction SilentlyContinue
    Remove-Item -Recurse -Force $folder -ErrorAction SilentlyContinue
}
