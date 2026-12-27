# Tests the check of updates on Windows with a real package: a signed one is taken. A changed one, one with a wrong key
# and one with expired metadata are refused. Each package gets the release manifest of candidate.py.
# Then an installed client takes signed packages from a stand-in of the management service and installs them by itself:
# first one that still has the old program, which the client must report as failed, then one with a really newer program.
# The keys are made here and thrown away. Run it only on a test computer, as administrator: it installs programs and,
# until it ends, trusts a certificate of its own.
param(
    [Parameter(Mandatory)] [string] $Name,
    [Parameter(Mandatory)] [string] $Msi,
    # Has a higher version, but the program of the first package.
    [Parameter(Mandatory)] [string] $NewerMsi,
    # Has a higher version than both, and the program of that version.
    [Parameter(Mandatory)] [string] $NextMsi,
    # The list of the components of the package.
    [Parameter(Mandatory)] [string] $Sbom,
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
# The stock client asks these for updates. During the test their names lead to the stand-in.
$outsideHosts = 'api.rustdesk.com', 'github.com'
# After an answer without an update, a client that asks somewhere else does it at once.
$quietSeconds = 15
$requests = $null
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
function Invoke-Check([string] $device, [string] $incoming = 'incoming-1') {
    $request = @{
        incoming = "$folder\$incoming"; state = "$folder\$device"; version = (Get-VersionOf $NewerMsi)
        installed = (Get-VersionOf $Msi); platform = 'windows'; architecture = 'x86_64'; kind = 'msi'
    }
    $answer = $request | ConvertTo-Json | & "$folder\target\release\proteodesk-update.exe" 2> "$folder\$device.log"
    $code = $LASTEXITCODE
    # A refusal is an expected end. The runner takes the last code for the end of the whole script.
    $global:LASTEXITCODE = 0
    $reason = "$(Get-Content "$folder\$device.log" -Raw)".Trim()
    Write-Host "CHECK ${device}: code $code $reason"
    @{ Code = $code; Answer = "$answer"; Reason = $reason }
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

function Get-Request([string] $purpose, [switch] $AfterReport) {
    if (-not (Test-Path $requests)) { return }
    $all = @(Get-Content $requests | ConvertFrom-Json)
    if ($AfterReport) { $all = @($all | Select-Object -Skip ([array]::IndexOf(@($all.purpose), 'update-result') + 1)) }
    $all | Where-Object purpose -eq $purpose | ForEach-Object body
}

function Invoke-Candidate {
    & python -B "$PSScriptRoot\candidate.py" @args
    if ($LASTEXITCODE -ne 0) { throw "FAIL candidate.py $args" }
}

# The package has the name of the product in a release, not the name of the test profile.
function Get-ReleaseName([string] $package) { "ProteoDesk-$(Get-VersionOf $package).msi" }

# Describes and signs one package as a release. The metadata of each release needs a higher number than the one before.
function Publish-Release([string] $package, [int] $number) {
    $files = "$folder\files-$number"
    $version = Get-VersionOf $package
    New-Item -ItemType Directory $files | Out-Null
    Copy-Item $package "$files\$(Get-ReleaseName $package)"
    Copy-Item $Sbom $files
    $commit = & git -C $PSScriptRoot rev-parse HEAD
    Invoke-Candidate make $files --rules "$PSScriptRoot\candidate-rules.json" --version $version --commit $commit
    Invoke-Candidate release "$files\release-$version.json" "$files\candidate.json" --channel stable
    Invoke-Publisher sign "$folder\keys" $files "$folder\incoming-$number" $number
}

# Starts the stand-in with one release and then the client, which asks soon after its start and later only every 30 minutes.
function Start-Case([string] $case, [string] $updates, [string] $package, [int] $number) {
    Stop-Service $Name -Force
    Get-Process $Name -ErrorAction SilentlyContinue | Stop-Process -Force
    # The packages have a check without a root of trust, which refuses everything.
    Copy-Item "$folder\target\release\proteodesk-update.exe" $installedFolder -Force
    if ($script:service) {
        Stop-Process $script:service -Force
        $script:service.WaitForExit()
    }
    $script:requests = "$Logs\update-requests-$number-$updates.log"
    $arguments = @(
        "`"$PSScriptRoot\update_service.py`"", '--files', "`"$folder\incoming-$number`"", '--log', "`"$requests`""
        '--certificate', "`"$folder\service.pem`"", '--key', "`"$folder\service.key`"", '--updates', $updates
        '--version', (Get-VersionOf $package), '--package', (Get-ReleaseName $package)
    )
    $script:service = Start-Process python -ArgumentList $arguments -PassThru -NoNewWindow
    Check "${case}: the stand-in answers" {
        if ($script:service.HasExited) { throw 'FAIL the stand-in of the management service ended' }
        Test-NetConnection $hostName -Port 443 -InformationLevel Quiet -WarningAction SilentlyContinue
    } 60
    Start-Service $Name
    Check "${case}: the client asks" { Get-Request 'update-check' } 180
}

function Get-ProgramVersion { (& "$installedFolder\$Name.exe" --version | Out-String).Trim() }

# Offers a package to the installed client and waits until it is installed and the client reported how that ended.
function Test-Update([string] $case, [string] $package, [int] $number, [string] $program, [string] $expected) {
    $before = Get-ProgramVersion
    Start-Case $case 'available' $package $number
    $machine = @(Get-Request 'update-check')[0]
    Check "${case}: it names its version and package" {
        "$($machine.version) $($machine.platform) $($machine.architecture) $($machine.kind)" -eq "$before windows x86_64 msi"
    }
    # Windows shows the version of a package with four parts, the name of the file has three.
    Check "${case}: the newer package is installed" { (Get-Version) -eq "$(Get-VersionOf $package).0" } 600
    Check "${case}: the service runs" {
        Get-Service $Name -ErrorAction SilentlyContinue | Where-Object Status -eq 'Running'
    } 120
    Check "${case}: the client reports the end" { Get-Request 'update-result' } 300
    $result = @(Get-Request 'update-result')[0]
    Write-Host "REPORT ${case}: $($result | ConvertTo-Json -Compress)"
    $report = 'version', 'result', 'reason' | Where-Object { $result.PSObject.Properties[$_] } | ForEach-Object { $result.$_ }
    Check "${case}: the report is '$expected'" { "$report" -eq $expected }
    Check "${case}: the installed program has version $program" { (Get-ProgramVersion) -eq $program }
    Check "${case}: the client asks again with version $program" {
        $again = @(Get-Request 'update-check' -AfterReport)
        $again.Count -gt 0 -and $again[0].version -eq $program
    } 60
    Start-Sleep -Seconds $quietSeconds
    Check "${case}: the package was downloaded once" {
        @(Get-Request 'update-file' | Where-Object { $_.part -eq 'targets' -and $_.name -like '*.msi' }).Count -eq 1
    }
    Check "${case}: one report was sent" { @(Get-Request 'update-result').Count -eq 1 }
}

# The names of all servers that were asked, also when the connection failed after that.
function Get-AskedServer {
    Get-Content "$Logs\update-requests-*.log" | ConvertFrom-Json | Where-Object purpose -eq 'server-name' |
        ForEach-Object { "$($_.body.name)" } | Sort-Object -Unique
}

try {
    Invoke-Cargo build --example test_release
    Invoke-Publisher keys "$folder\keys"
    Invoke-Publisher keys "$folder\foreign-keys"
    $env:PROTEODESK_UPDATE_ROOT = "$folder\keys\1.root.json"
    Invoke-Cargo build --bin proteodesk-update

    Publish-Release $NewerMsi 1
    Publish-Release $NextMsi 2

    $taken = Invoke-Check 'first'
    Check 'update: the signed package is taken' { $taken.Code -eq 0 }
    $checked = $taken.Answer | ConvertFrom-Json
    $hash = (Get-FileHash $NewerMsi).Hash
    Check 'update: the checked file is the package' { (Get-FileHash $checked.file).Hash -eq $hash }
    Check 'update: the answer has the checksum of the package' { $checked.sha256 -eq $hash }

    $downloaded = @(Get-ChildItem "$folder\incoming-1\targets" -Filter '*.msi')
    Check 'update: one package was downloaded' { $downloaded.Count -eq 1 }
    Add-Content $downloaded[0] 'changed'
    $changed = Invoke-Check 'second'
    Check 'update: the changed package is refused' { $changed.Code -eq $refused -and $changed.Answer -eq '' }
    Copy-Item $NewerMsi $downloaded[0] -Force

    Invoke-Publisher sign "$folder\foreign-keys" "$folder\files-1" "$folder\incoming-foreign" 1
    $foreign = Invoke-Check 'third' 'incoming-foreign'
    Check 'update: the package with a wrong key is refused' {
        $foreign.Code -eq $refused -and $foreign.Answer -eq '' -and $foreign.Reason -like '*not signed with a trusted key'
    }
    Invoke-Publisher sign-expired "$folder\keys" "$folder\files-1" "$folder\incoming-expired" 1
    $expired = Invoke-Check 'fourth' 'incoming-expired'
    Check 'update: the package with expired metadata is refused' {
        $expired.Code -ne 0 -and $expired.Answer -eq '' -and $expired.Reason -like '*has expired'
    }

    $hosts = Get-Content $hostsFile -Raw
    Add-Content $hostsFile "`r`n127.0.0.1 $hostName $outsideHosts"
    $certificate = New-Certificate
    Edit-Trust 'add' $certificate
    Check 'automatic update: install the older package' { (Invoke-Msi '/i' $Msi 'update-install') -eq 0 }

    $old = Get-VersionOf $Msi
    $newer = Get-VersionOf $NewerMsi
    $next = Get-VersionOf $NextMsi
    Test-Update 'update with the old program' $NewerMsi 1 $old "$newer failed The installation ended with version $old"
    Test-Update 'update with a newer program' $NextMsi 2 $next "$next installed"

    Start-Case 'updates switched off' 'disabled' $NextMsi 2
    Start-Sleep -Seconds $quietSeconds
    Check 'updates switched off: the client downloads nothing' { -not (Get-Request 'update-file') }
    Check 'updates: the client asked only its management service' { "$(Get-AskedServer)" -eq $hostName }
    # The check above says something only when the stand-in sees such a question.
    foreach ($outside in $outsideHosts) {
        & curl.exe --silent --output NUL --max-time 10 "https://$outside/"
        # Only the name matters: the stand-in has no certificate for it.
        $global:LASTEXITCODE = 0
        Check "updates: a question to $outside would be seen" { (Get-AskedServer) -contains $outside } 10
    }
    Check 'automatic update: remove the package' { (Invoke-Msi '/x' $NextMsi 'update-remove') -eq 0 }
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
