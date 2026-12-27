# Installs ProteoDesk beside the stock RustDesk and removes one after the other. Neither may replace, stop or change
# the other. It installs programs, so run it only on a test computer, as administrator.
param(
    [Parameter(Mandatory)] [string] $Msi,
    [Parameter(Mandatory)] [string] $OriginalMsi,
    [Parameter(Mandatory)] [string] $Program,
    [Parameter(Mandatory)] [string] $Logs
)
Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'
$Name = 'ProteoDesk'
$original = 'RustDesk'
. "$PSScriptRoot\windows-test.ps1"
$serviceSettings = "$env:windir\ServiceProfiles\LocalService\AppData\Roaming"

function Test-Running([string] $product, [string] $when) {
    Check "${when}: the service $product runs" {
        Get-Service $product -ErrorAction SilentlyContinue | Where-Object Status -eq 'Running'
    } 90
    Check "${when}: $product is installed once" { @(Get-Version $product).Count -eq 1 }
}

function Test-Removed([string] $product, [string] $when) {
    Check "${when}: the service $product is gone" { -not (Get-Service $product -ErrorAction SilentlyContinue) } 90
    Check "${when}: the program $product is gone" { -not (Test-Path "$env:ProgramFiles\$product\$product.exe") } 90
    Check "${when}: $product is not in the list of programs" { -not (Get-Version $product) }
}

# Everything on the computer that belongs to one product and must not change by the other one.
function Get-State([string] $product) {
    $service = Get-CimInstance Win32_Service -Filter "Name='$product'"
    "service $($service.PathName) $($service.StartName) $($service.StartMode) process $($service.ProcessId)"
    Get-ChildItem "$env:ProgramFiles\$product" -Recurse -File | Sort-Object FullName |
        ForEach-Object { "file $($_.FullName) $((Get-FileHash $_.FullName).Hash)" }
    foreach ($key in ".$product", $product) {
        reg.exe query "HKLM\SOFTWARE\Classes\$key" /s 2>$null
    }
    Get-NetFirewallRule -DisplayName "$product*" -ErrorAction SilentlyContinue | Sort-Object Name |
        ForEach-Object { "firewall $($_.DisplayName) $($_.Direction) $($_.Action) $($_.Enabled)" }
}

function Test-Unchanged([string] $product, [string[]] $before, [string] $when) {
    $difference = Compare-Object $before (Get-State $product)
    $difference | Format-Table -AutoSize | Out-String -Width 300 | Write-Host
    Check "${when}: $product is unchanged" { -not $difference }
}

Check 'before: neither is installed' { -not (Get-Service $Name, $original -ErrorAction SilentlyContinue) }

Check 'RustDesk first: msiexec' { (Invoke-Msi '/i' $OriginalMsi 'original-install') -eq 0 }
Test-Running $original 'RustDesk first'
Check 'RustDesk first: it has its settings' { Test-Path "$serviceSettings\$original\config\$original.toml" } 60
$originalState = Get-State $original
Check 'RustDesk first: its state is complete' {
    foreach ($kind in 'service', 'file', 'HKEY', 'firewall') {
        if (-not ($originalState -match "^$kind ?")) { Write-Host "nothing of the kind: $kind"; return $false }
    }
    $true
}

Check 'both: msiexec' { (Invoke-Msi '/i' $Msi 'beside-install') -eq 0 }
Test-Running $Name 'both'
Test-Running $original 'both'
Test-Unchanged $original $originalState 'both'
Check 'both: ProteoDesk has settings of its own' { Test-Path "$serviceSettings\$Name\config\$Name.toml" } 60
Check 'both: each has an ID of its own' {
    $own = (& "$env:ProgramFiles\$Name\$Name.exe" --get-id | Out-String).Trim()
    $other = (& "$env:ProgramFiles\$original\$original.exe" --get-id | Out-String).Trim()
    Write-Host "$Name $own, $original $other"
    $own -match '^\d{9}$' -and $other -match '^\d+$' -and $own -ne $other
} 60
$state = Get-State $Name
Check 'both: nothing of ProteoDesk points to RustDesk' {
    # The signed printer driver keeps the name of its files.
    -not ($state -match $original -notmatch 'RustDeskPrinterDriver')
}

Check 'ProteoDesk removed: msiexec' { (Invoke-Msi '/x' $Msi 'beside-remove') -eq 0 }
Test-Removed $Name 'ProteoDesk removed'
Test-Running $original 'ProteoDesk removed'
Test-Unchanged $original $originalState 'ProteoDesk removed'

Start-Process "$Program\$Name.exe" -ArgumentList '--silent-install'
Test-Running $Name 'installed by the program'
Test-Unchanged $original $originalState 'installed by the program'
Start-Process "$env:ProgramFiles\$Name\$Name.exe" -ArgumentList '--uninstall'
Test-Removed $Name 'removed by the program'
Test-Unchanged $original $originalState 'removed by the program'

Check 'ProteoDesk again: msiexec' { (Invoke-Msi '/i' $Msi 'beside-again') -eq 0 }
Test-Running $Name 'ProteoDesk again'
$state = Get-State $Name
Check 'RustDesk removed: msiexec' { (Invoke-Msi '/x' $OriginalMsi 'original-remove') -eq 0 }
Test-Removed $original 'RustDesk removed'
Test-Running $Name 'RustDesk removed'
Test-Unchanged $Name $state 'RustDesk removed'

Check 'end: msiexec' { (Invoke-Msi '/x' $Msi 'beside-end') -eq 0 }
Test-Removed $Name 'end'
Write-Host 'ALL PASSED'
