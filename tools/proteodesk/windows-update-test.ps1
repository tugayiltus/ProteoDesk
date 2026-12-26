# Tests the check of updates on Windows with a real package: a signed one is taken, a changed one is refused.
# Then an installed client takes the signed package from a stand-in of the management service and installs it by itself.
# The keys are made here and thrown away. Run it only on a test computer, as administrator: it installs programs and,
# until it ends, trusts a certificate of its own.
param(
    [Parameter(Mandatory)] [string] $Name,
    [Parameter(Mandatory)] [string] $Msi,
    [Parameter(Mandatory)] [string] $NewerMsi,
    [Parameter(Mandatory)] [string] $RustVersion,
    [Parameter(Mandatory)] [string] $Logs
)
Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'
. "$PSScriptRoot\windows-test.ps1"
$source = "$PSScriptRoot\..\..\proteodesk\update"
$folder = "$([System.IO.Path]::GetTempPath())update-test-$([guid]::NewGuid())"
$refused = 2
$hostName = 'desk.example.com' # From the test profile.
$hostsFile = "$env:windir\System32\drivers\etc\hosts"
$installedFolder = "$env:ProgramFiles\$Name"
$requests = "$Logs\update-requests.log"
$certificate = $null
$service = $null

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
    $code = $LASTEXITCODE
    # A refusal is an expected end. The runner takes the last code for the end of the whole script.
    $global:LASTEXITCODE = 0
    @{ Code = $code; Answer = "$answer" }
}

# Makes an authority that this computer trusts, and a certificate for the name of the management service.
function New-Certificate {
    $sha256 = [System.Security.Cryptography.HashAlgorithmName]::SHA256
    $padding = [System.Security.Cryptography.RSASignaturePadding]::Pkcs1
    $from = [DateTimeOffset]::UtcNow.AddDays(-1)
    $to = [DateTimeOffset]::UtcNow.AddDays(1)

    $authorityKey = [System.Security.Cryptography.RSA]::Create(2048)
    $request = [System.Security.Cryptography.X509Certificates.CertificateRequest]::new(
        'CN=ProteoDesk update test', $authorityKey, $sha256, $padding)
    $request.CertificateExtensions.Add(
        [System.Security.Cryptography.X509Certificates.X509BasicConstraintsExtension]::new($true, $false, 0, $true))
    $authority = $request.CreateSelfSigned($from, $to)

    $key = [System.Security.Cryptography.RSA]::Create(2048)
    $request = [System.Security.Cryptography.X509Certificates.CertificateRequest]::new(
        "CN=$hostName", $key, $sha256, $padding)
    $names = [System.Security.Cryptography.X509Certificates.SubjectAlternativeNameBuilder]::new()
    $names.AddDnsName($hostName)
    $request.CertificateExtensions.Add($names.Build())
    $leaf = $request.Create($authority, $from, $to, [byte[]](1..8))
    Set-Content "$folder\service.pem" $leaf.ExportCertificatePem()
    Set-Content "$folder\service.key" $key.ExportPkcs8PrivateKeyPem()
    # Only the certificate goes to the store, never its key.
    [System.Security.Cryptography.X509Certificates.X509Certificate2]::new($authority.RawData)
}

function Edit-Trust([string] $change, $authority) {
    $store = [System.Security.Cryptography.X509Certificates.X509Store]::new('Root', 'LocalMachine')
    $store.Open('ReadWrite')
    if ($change -eq 'add') { $store.Add($authority) } else { $store.Remove($authority) }
    $store.Close()
}

function Get-Request([string] $purpose) {
    if (Test-Path $requests) {
        Get-Content $requests | ConvertFrom-Json | Where-Object purpose -eq $purpose | ForEach-Object body
    }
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
    Check 'update: the signed package is taken' { $taken.Code -eq 0 }
    $checked = $taken.Answer | ConvertFrom-Json
    $hash = (Get-FileHash $NewerMsi).Hash
    Check 'update: the checked file is the package' { (Get-FileHash $checked.file).Hash -eq $hash }
    Check 'update: the answer has the checksum of the package' { $checked.sha256 -eq $hash }

    $downloaded = @(Get-ChildItem "$folder\incoming\targets" -Filter '*.msi')
    Check 'update: one package was downloaded' { $downloaded.Count -eq 1 }
    Add-Content $downloaded[0] 'changed'
    $changed = Invoke-Check 'second'
    Check 'update: the changed package is refused' { $changed.Code -eq $refused -and $changed.Answer -eq '' }
    Copy-Item $NewerMsi $downloaded[0] -Force

    $hosts = Get-Content $hostsFile -Raw
    Add-Content $hostsFile "`r`n127.0.0.1 $hostName"
    $certificate = New-Certificate
    Edit-Trust 'add' $certificate
    Check 'automatic update: install the older package' { (Invoke-Msi '/i' $Msi 'update-install') -eq 0 }
    # The packages have a check without a root of trust, which refuses everything.
    Stop-Service $Name -Force
    Get-Process $Name -ErrorAction SilentlyContinue | Stop-Process -Force
    Copy-Item "$folder\target\release\proteodesk-update.exe" $installedFolder -Force
    $arguments = @(
        "`"$PSScriptRoot\update_service.py`"", '--files', "`"$folder\incoming`"", '--log', "`"$requests`""
        '--certificate', "`"$folder\service.pem`"", '--key', "`"$folder\service.key`""
        '--version', (Get-VersionOf $NewerMsi), '--package', (Split-Path $NewerMsi -Leaf)
    )
    $service = Start-Process python -ArgumentList $arguments -PassThru -NoNewWindow
    Check 'automatic update: the stand-in answers' {
        if ($service.HasExited) { throw 'FAIL the stand-in of the management service ended' }
        Test-NetConnection $hostName -Port 443 -InformationLevel Quiet -WarningAction SilentlyContinue
    } 60
    Start-Service $Name

    Check 'automatic update: the client asks' { Get-Request 'update-check' } 180
    $machine = @(Get-Request 'update-check')[0]
    Check 'automatic update: it names its version and package' {
        "$($machine.version) $($machine.platform) $($machine.architecture) $($machine.kind)" -eq
            "$(Get-VersionOf $Msi) windows x86_64 msi"
    }
    # Windows shows the version of a package with four parts, the name of the file has three.
    Check 'automatic update: the newer package is installed' { (Get-Version) -eq "$(Get-VersionOf $NewerMsi).0" } 600
    Check 'automatic update: the service runs' {
        Get-Service $Name -ErrorAction SilentlyContinue | Where-Object Status -eq 'Running'
    } 120
    Check 'automatic update: the client reports the end' { Get-Request 'update-result' } 300
    # Both packages have the same program, so it cannot find the version of the newer one in itself.
    $result = @(Get-Request 'update-result')[0]
    Check 'automatic update: the report has the version that runs' {
        "$($result.version) $($result.result) $($result.reason)" -eq
            "$(Get-VersionOf $NewerMsi) failed The installation ended with version $(Get-VersionOf $Msi)"
    }
    Check 'automatic update: remove the package' { (Invoke-Msi '/x' $NewerMsi 'update-remove') -eq 0 }
    Write-Host 'ALL PASSED'
} finally {
    if ($service -and -not $service.HasExited) { Stop-Process $service -Force }
    if ($certificate) {
        Edit-Trust 'remove' $certificate
        Set-Content $hostsFile $hosts -NoNewline
    }
    Remove-Item Env:PROTEODESK_UPDATE_ROOT -ErrorAction SilentlyContinue
    Remove-Item -Recurse -Force $folder -ErrorAction SilentlyContinue
}
