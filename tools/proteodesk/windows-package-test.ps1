# Tests the packages of a Windows client on a clean computer: installation, settings of the profile, upgrade,
# refused downgrade, rollback and removal. It installs programs, so run it only on a test computer, as administrator.
param(
    [Parameter(Mandatory)] [string] $Name,
    [Parameter(Mandatory)] [string] $Msi,
    [Parameter(Mandatory)] [string] $NewerMsi,
    [Parameter(Mandatory)] [string] $Exe,
    [Parameter(Mandatory)] [string] $Logs
)
Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'
$program = "$env:ProgramFiles\$Name\$Name.exe"
$productKeys = 'HKLM:\SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall\*'
$downgradeRefused = 1603

function Check([string] $what, [scriptblock] $test, [int] $seconds = 0) {
    $end = (Get-Date).AddSeconds($seconds)
    while (-not (& $test)) {
        if ((Get-Date) -ge $end) { throw "FAIL $what" }
        Start-Sleep -Seconds 2
    }
    Write-Host "PASS $what"
}

function Invoke-Msi([string] $action, [string] $package, [string] $log) {
    $arguments = "$action `"$package`" /qn /norestart /l*v `"$Logs\$log.log`" LAUNCH_TRAY_APP=N"
    (Start-Process msiexec -ArgumentList $arguments -Wait -PassThru).ExitCode
}

function Get-Setting([string] $setting) { (& $program --option $setting | Out-String).Trim() }
function Get-DeviceId { (& $program --get-id | Out-String).Trim() }
function Get-Version {
    Get-ItemProperty $productKeys | Where-Object { $_.PSObject.Properties['DisplayName'] -and $_.DisplayName -eq $Name } |
        ForEach-Object { $_.DisplayVersion }
}

function Test-Installed([string] $when) {
    Check "${when}: the service runs" { Get-Service $Name -ErrorAction SilentlyContinue | Where-Object Status -eq 'Running' } 90
    Check "${when}: the program is there" { Test-Path $program }
    Check "${when}: the check of updates refuses without a root of trust" {
        '' | & "$env:ProgramFiles\$Name\proteodesk-update.exe" 2>$null
        $LASTEXITCODE -eq 2
    }
    Check "${when}: ID server of the profile" { (Get-Setting 'custom-rendezvous-server') -eq 'id.example.com' } 30
    Check "${when}: relay of the profile" { (Get-Setting 'relay-server') -eq 'relay.example.com:21117' }
    Check "${when}: management service of the profile" { (Get-Setting 'api-server') -eq 'https://desk.example.com' }
    Check "${when}: key of the profile" { (Get-Setting 'key') -eq '11qYAYKxCrfVS/7TyWQHOg7hcvPapiMlrwIaaPcHURo=' }
    Check "${when}: fixed setting of the profile" { (Get-Setting 'enable-tunnel') -eq 'N' }
    Check "${when}: access mode that keeps the fixed settings" { (Get-Setting 'access-mode') -eq 'custom' }
}

function Test-Removed([string] $when) {
    Check "${when}: the service is gone" { -not (Get-Service $Name -ErrorAction SilentlyContinue) } 90
    Check "${when}: the program is gone" { -not (Test-Path $program) } 90
}

Check 'before: nothing is installed' { -not (Test-Path $program) -and -not (Get-Service $Name -ErrorAction SilentlyContinue) }

Check 'install: msiexec' { (Invoke-Msi '/i' $Msi 'install') -eq 0 }
Test-Installed 'install'
$version = Get-Version
$id = Get-DeviceId
Check 'install: the device has an ID' { $id -match '^\d{6,}$' }
Check 'install: default setting of the profile' { (Get-Setting 'enable-audio') -eq 'N' }
& $program --option enable-audio Y | Out-Null
Check 'install: the user can change a default' { (Get-Setting 'enable-audio') -ne 'N' } 30
& $program --option enable-tunnel Y | Out-Null
& $program --option access-mode full | Out-Null
& $program --option custom-rendezvous-server other.example.com | Out-Null
Start-Sleep -Seconds 3
Test-Installed 'after an attempt to change fixed settings'

Check 'upgrade: msiexec' { (Invoke-Msi '/i' $NewerMsi 'upgrade') -eq 0 }
Test-Installed 'upgrade'
$newer = Get-Version
Check "upgrade: one product, $version is now $newer" { @($newer).Count -eq 1 -and [version] $newer -gt [version] $version }
Check 'upgrade: the ID stays' { (Get-DeviceId) -eq $id }
Check 'upgrade: the setting of the user stays' { (Get-Setting 'enable-audio') -ne 'N' }

Check 'downgrade: msiexec refuses' { (Invoke-Msi '/i' $Msi 'downgrade') -eq $downgradeRefused }
Test-Installed 'after the refused downgrade'
Check 'downgrade: the version stays' { (Get-Version) -eq $newer }

Check 'rollback: remove the newer package' { (Invoke-Msi '/x' $NewerMsi 'rollback-remove') -eq 0 }
Test-Removed 'rollback'
Check 'rollback: install the older package' { (Invoke-Msi '/i' $Msi 'rollback-install') -eq 0 }
Test-Installed 'rollback'
Check 'rollback: the older version is back' { (Get-Version) -eq $version }
Check 'rollback: the ID stays' { (Get-DeviceId) -eq $id }

Check 'removal: msiexec' { (Invoke-Msi '/x' $Msi 'remove') -eq 0 }
Test-Removed 'removal'

# The stock client takes a server from the name of its file. A build with a profile must not.
$renamed = "$(Split-Path $Exe)\$Name-host=other.example.com,key=other,.exe"
Copy-Item $Exe $renamed
Start-Process $renamed -ArgumentList '--server'
$userLogs = "$env:APPDATA\$Name\log\server"
Check 'renamed exe: it goes to the ID server of the profile' {
    # The folder comes with the first line of the log, and Select-String stops the test without it.
    (Test-Path $userLogs) -and (Select-String -Path "$userLogs\*" -SimpleMatch 'start rendezvous mediator of id.example.com' -Quiet)
} 120
Check 'renamed exe: it does not go to the server in its name' { -not (Select-String -Path "$userLogs\*" -SimpleMatch 'other.example.com' -Quiet) }
Get-Process $Name | Stop-Process -Force

Start-Process $Exe -ArgumentList '--silent-install'
Test-Installed 'installation with the exe'
Start-Process $program -ArgumentList '--uninstall'
Test-Removed 'removal of the exe installation'
Write-Host 'ALL PASSED'
