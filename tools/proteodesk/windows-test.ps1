# Shared parts of the tests on Windows. The script that takes them in has the parameters $Name and $Logs.
$productKeys = 'SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall'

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
    # An installer may remove a key while this reads the list. OpenSubKey gives nothing for a missing key, and fails otherwise.
    $products = [Microsoft.Win32.Registry]::LocalMachine.OpenSubKey($productKeys)
    foreach ($entry in $products.GetSubKeyNames()) {
        $key = $products.OpenSubKey($entry)
        if (-not $key) { continue }
        if ($key.GetValue('DisplayName') -eq $product) { $key.GetValue('DisplayVersion') }
        $key.Dispose()
    }
    $products.Dispose()
}
