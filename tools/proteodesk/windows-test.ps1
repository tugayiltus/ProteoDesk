# Shared parts of the tests on Windows. The script that takes them in has the parameters $Name and $Logs.
$productKeys = 'HKLM:\SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall\*'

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

function Get-Version([string] $product = $Name) {
    Get-ItemProperty $productKeys | Where-Object { $_.PSObject.Properties['DisplayName'] -and $_.DisplayName -eq $product } |
        ForEach-Object { $_.DisplayVersion }
}
