param(
    [Parameter(Mandatory)][ValidateSet("configure", "verify")][string]$Mode,
    [string]$Installer,
    [string]$Scratch,
    [string]$Version
)
$ErrorActionPreference = "Stop"
$expected = $env:WINDOWS_CERTIFICATE_SHA256
if ($expected -notmatch '^[0-9A-Fa-f]{64}$') {
    throw "WINDOWS_CERTIFICATE_SHA256 must be the full SHA-256 leaf certificate fingerprint"
}

function Assert-ExpectedCertificate($Certificate) {
    if (-not $Certificate -or $Certificate.GetCertHashString([Security.Cryptography.HashAlgorithmName]::SHA256) -ne $expected) {
        throw "The certificate does not match the pinned Windows signer"
    }
}

if ($Mode -eq "configure") {
    if (-not $env:WINDOWS_CERTIFICATE -or -not $env:WINDOWS_CERTIFICATE_PASSWORD) {
        throw "WINDOWS_CERTIFICATE and WINDOWS_CERTIFICATE_PASSWORD are required"
    }
    $certPath = Join-Path $env:RUNNER_TEMP "900pdf-windows-signing.pfx"
    try {
        [IO.File]::WriteAllBytes($certPath, [Convert]::FromBase64String($env:WINDOWS_CERTIFICATE))
        $password = ConvertTo-SecureString -String $env:WINDOWS_CERTIFICATE_PASSWORD -AsPlainText -Force
        $imported = @(Import-PfxCertificate -FilePath $certPath -CertStoreLocation Cert:\CurrentUser\My -Password $password)
        $cert = @($imported | Where-Object HasPrivateKey)
        if ($cert.Count -ne 1) {
            throw "Expected one private signing key in WINDOWS_CERTIFICATE"
        }
        Assert-ExpectedCertificate $cert[0]
        @{
            bundle = @{
                windows = @{
                    digestAlgorithm = "sha256"
                    certificateThumbprint = $cert[0].Thumbprint
                    timestampUrl = "https://timestamp.digicert.com"
                    tsp = $true
                }
            }
        } | ConvertTo-Json -Depth 10 | Set-Content -Path "src-tauri/tauri.windows.signing.json" -Encoding utf8
    } finally {
        Remove-Item -LiteralPath $certPath -Force -ErrorAction SilentlyContinue
    }
    exit
}

$signTool = Get-ChildItem "${env:ProgramFiles(x86)}\Windows Kits\10\bin\*\x64\signtool.exe" |
    Sort-Object FullName -Descending | Select-Object -First 1
if (-not $signTool) {
    throw "Windows SDK SignTool was not found"
}

function Assert-Authenticode($Path) {
    & $signTool.FullName verify /pa /all /v $Path | Out-Host
    if ($LASTEXITCODE -ne 0) {
        throw "SignTool did not verify $Path"
    }
    $signature = Get-AuthenticodeSignature -LiteralPath $Path
    if ($signature.Status -ne "Valid" -or $signature.SignatureType -ne "Authenticode" -or -not $signature.TimeStamperCertificate) {
        throw "Missing or invalid timestamped Authenticode signature on $Path"
    }
    Assert-ExpectedCertificate $signature.SignerCertificate
}

Assert-Authenticode $Installer
# ProductVersion is numeric in WiX. Tauri maps a numeric suffix to a fourth component.
$msiVersion = $Version -replace '[-+]', '.'
$msiApi = New-Object -ComObject WindowsInstaller.Installer
$database = $msiApi.GetType().InvokeMember("OpenDatabase", "InvokeMethod", $null, $msiApi, @($Installer, 0))
$view = $database.GetType().InvokeMember("OpenView", "InvokeMethod", $null, $database,
    @('SELECT `Value` FROM `Property` WHERE `Property` = ''ProductVersion'''))
$null = $view.GetType().InvokeMember("Execute", "InvokeMethod", $null, $view, $null)
$record = $view.GetType().InvokeMember("Fetch", "InvokeMethod", $null, $view, $null)
$actual = $record.GetType().InvokeMember("StringData", "GetProperty", $null, $record, @(1))
if ($actual -ne $msiVersion) {
    throw "Unexpected MSI ProductVersion $actual (expected $msiVersion)"
}
$null = $view.GetType().InvokeMember("Close", "InvokeMethod", $null, $view, $null)

$appRoot = Join-Path $Scratch "app"
$log = Join-Path $Scratch "msi-extract.log"
$extraction = Start-Process msiexec.exe -ArgumentList "/a `"$Installer`" /qn TARGETDIR=`"$appRoot`" /log `"$log`"" -Wait -PassThru
if ($extraction.ExitCode -ne 0) {
    throw "Administrative MSI extraction failed (exit $($extraction.ExitCode))"
}
$exe = @(Get-ChildItem -LiteralPath $appRoot -Recurse -Filter "ninehundredpdf.exe" -File)
if ($exe.Count -ne 1) {
    throw "Expected exactly one installed ninehundredpdf.exe"
}
Assert-Authenticode $exe[0].FullName
