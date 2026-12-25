param(
    [Parameter(Mandatory)][ValidateSet("configure", "verify")][string]$Mode,
    [string]$Installer,
    [string]$Scratch,
    [string]$Version
)
$ErrorActionPreference = "Stop"
$expected = $env:WINDOWS_CERTIFICATE_SHA256
if ($expected -notmatch '\A[0-9A-Fa-f]{64}\z') {
    throw "WINDOWS_CERTIFICATE_SHA256 must be the full SHA-256 leaf certificate fingerprint"
}

function Assert-ExpectedCertificate($Certificate) {
    if (-not $Certificate -or $Certificate.GetCertHashString([Security.Cryptography.HashAlgorithmName]::SHA256) -ne $expected) {
        throw "The certificate does not match the pinned Windows signer"
    }
}

$timestampUrl = "https://timestamp.digicert.com"

function Get-PfxSigningConfig {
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
        return @{
            digestAlgorithm = "sha256"
            certificateThumbprint = $cert[0].Thumbprint
            timestampUrl = $timestampUrl
            tsp = $true
        }
    } finally {
        Remove-Item -LiteralPath $certPath -Force -ErrorAction SilentlyContinue
    }
}

function Get-AzureSigningConfig {
    $vaultName = $env:WINDOWS_AZURE_VAULT_NAME
    if ($vaultName -notmatch '\A[A-Za-z][A-Za-z0-9-]{1,22}[A-Za-z0-9]\z' -or $vaultName -match '--') {
        throw "WINDOWS_AZURE_VAULT_NAME must be a Key Vault name of 3 to 24 characters"
    }
    $certificateName = $env:WINDOWS_AZURE_CERTIFICATE_NAME
    if ($certificateName -notmatch '\A[A-Za-z0-9-]{1,127}\z') {
        throw "WINDOWS_AZURE_CERTIFICATE_NAME must be a Key Vault certificate name of 1 to 127 characters"
    }
    if ([string]::IsNullOrWhiteSpace($env:AZURE_TENANT_ID) -or
        [string]::IsNullOrWhiteSpace($env:AZURE_CLIENT_ID) -or
        [string]::IsNullOrWhiteSpace($env:AZURE_CLIENT_SECRET)) {
        throw "AZURE_TENANT_ID, AZURE_CLIENT_ID and AZURE_CLIENT_SECRET are required"
    }
    $signer = Join-Path $env:RUNNER_TEMP "AzureSignTool.exe"
    if (-not (Test-Path -LiteralPath $signer -PathType Leaf)) {
        throw "AzureSignTool.exe was not found in RUNNER_TEMP"
    }
    return @{
        signCommand = @{
            cmd = $signer
            args = @(
                'sign'
                '-kvm'
                '-kvu', "https://$vaultName.vault.azure.net"
                # Keep certificate names that start with a hyphen in the option value.
                "--azure-key-vault-certificate=$certificateName"
                '-fd', 'sha256'
                '-tr', $timestampUrl
                '-td', 'sha256'
                '%1'
            )
        }
    }
}

if ($Mode -eq "configure") {
    $signingMode = $env:WINDOWS_SIGNING_MODE
    if (-not $signingMode) { $signingMode = 'pfx' }
    switch ($signingMode) {
        'pfx' { $windows = Get-PfxSigningConfig }
        'azure-key-vault' { $windows = Get-AzureSigningConfig }
        default { throw "WINDOWS_SIGNING_MODE must be pfx or azure-key-vault" }
    }
    @{ bundle = @{ windows = $windows } } | ConvertTo-Json -Depth 10 |
        Set-Content -LiteralPath "src-tauri/tauri.windows.signing.json" -Encoding utf8
    return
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
# Tauri signs externalBin entries before copying them into the MSI.
Assert-Authenticode (Join-Path $exe[0].DirectoryName '900pdf-ocr.exe')
# Tauri signs the unsigned PDFium DLL in the verified staging tree while building the MSI.
Assert-Authenticode (Join-Path $exe[0].DirectoryName 'pdfium/windows-x86_64/pdfium.dll')
