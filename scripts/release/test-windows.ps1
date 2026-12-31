$ErrorActionPreference = 'Stop'

$script = Join-Path $PSScriptRoot 'windows.ps1'
$scratch = Join-Path ([IO.Path]::GetTempPath()) "900pdf windows signing $([Guid]::NewGuid())"
$configPath = 'src-tauri/tauri.windows.signing.json'
$credentials = @('AZURE_TENANT_ID', 'AZURE_CLIENT_ID', 'AZURE_CLIENT_SECRET')
$environmentNames = $credentials + @(
    'RUNNER_TEMP', 'WINDOWS_SIGNING_MODE', 'WINDOWS_CERTIFICATE_SHA256',
    'WINDOWS_AZURE_VAULT_NAME', 'WINDOWS_AZURE_CERTIFICATE_NAME',
    'WINDOWS_CERTIFICATE', 'WINDOWS_CERTIFICATE_PASSWORD'
)
$savedEnvironment = @{}
foreach ($name in $environmentNames) {
    $savedEnvironment[$name] = [Environment]::GetEnvironmentVariable($name)
    [Environment]::SetEnvironmentVariable($name, $null)
}

function Assert-Equal($Actual, $Expected, $Description) {
    if ($Actual -cne $Expected) {
        throw "Unexpected $Description"
    }
}

function Assert-ConfigurationFailure($ExpectedMessage) {
    Remove-Item -LiteralPath $configPath -ErrorAction SilentlyContinue
    try {
        & $script -Mode configure
    } catch {
        if ($_.Exception.Message -notlike "*$ExpectedMessage*") { throw }
        Assert-Equal (Test-Path -LiteralPath $configPath) $false 'configuration written after failure'
        return
    }
    throw "Signing configuration should fail with $ExpectedMessage"
}

# The PFX branch uses a local fixture without importing anything into the user store.
function Import-PfxCertificate($FilePath, $CertStoreLocation, $Password) {
    Assert-Equal (Test-Path -LiteralPath $FilePath -PathType Leaf) $true 'temporary PFX'
    Assert-Equal $CertStoreLocation 'Cert:\CurrentUser\My' 'PFX store'
    $fixtureCertificate
}

$rsa = [Security.Cryptography.RSA]::Create(2048)
$fixtureCertificate = $null
New-Item -ItemType Directory -Path (Join-Path $scratch 'src-tauri') -Force | Out-Null
Push-Location -LiteralPath $scratch
try {
    $request = [Security.Cryptography.X509Certificates.CertificateRequest]::new(
        'CN=900PDF signing configuration fixture', $rsa,
        [Security.Cryptography.HashAlgorithmName]::SHA256,
        [Security.Cryptography.RSASignaturePadding]::Pkcs1)
    $now = [DateTimeOffset]::UtcNow
    $fixtureCertificate = $request.CreateSelfSigned($now.AddMinutes(-1), $now.AddMinutes(10))
    $fingerprint = $fixtureCertificate.GetCertHashString([Security.Cryptography.HashAlgorithmName]::SHA256)
    $env:RUNNER_TEMP = $scratch
    $env:WINDOWS_CERTIFICATE_SHA256 = $fingerprint
    $env:WINDOWS_CERTIFICATE = [Convert]::ToBase64String([byte[]]@(1, 2, 3))
    $env:WINDOWS_CERTIFICATE_PASSWORD = 'local-fixture-password'
    foreach ($mode in @('', 'pfx')) {
        $env:WINDOWS_SIGNING_MODE = $mode
        & $script -Mode configure
        $config = (Get-Content -Raw -LiteralPath $configPath | ConvertFrom-Json).bundle.windows
        Assert-Equal $config.certificateThumbprint $fixtureCertificate.Thumbprint 'PFX signing thumbprint'
        Assert-Equal $config.digestAlgorithm 'sha256' 'PFX digest'
        Assert-Equal $config.timestampUrl 'https://timestamp.digicert.com' 'PFX timestamp URL'
        Assert-Equal $config.tsp $true 'PFX RFC 3161 timestamp setting'
        Assert-Equal $config.signCommand $null 'custom command in PFX mode'
    }
    $env:WINDOWS_CERTIFICATE_SHA256 = '0' * 64
    Assert-ConfigurationFailure 'does not match the pinned Windows signer'
    Assert-Equal (Test-Path -LiteralPath (Join-Path $scratch '900pdf-windows-signing.pfx')) $false 'temporary PFX cleanup'

    $env:WINDOWS_CERTIFICATE_SHA256 = $fingerprint
    $env:WINDOWS_SIGNING_MODE = 'unexpected'
    Assert-ConfigurationFailure 'WINDOWS_SIGNING_MODE'
    $env:WINDOWS_SIGNING_MODE = 'azure-key-vault'
    $env:WINDOWS_CERTIFICATE_SHA256 = "$fingerprint`n"
    Assert-ConfigurationFailure 'WINDOWS_CERTIFICATE_SHA256'
    $env:WINDOWS_CERTIFICATE_SHA256 = $fingerprint

    $env:WINDOWS_AZURE_CERTIFICATE_NAME = 'release-signer'
    foreach ($invalidVault in @('', 'ab', '2vault', 'test--vault', 'https://other.invalid', "vault`n")) {
        $env:WINDOWS_AZURE_VAULT_NAME = $invalidVault
        Assert-ConfigurationFailure 'WINDOWS_AZURE_VAULT_NAME'
    }
    $env:WINDOWS_AZURE_VAULT_NAME = 'test-vault'
    foreach ($invalidCertificate in @('', 'signer/latest', 'escape value', ('a' * 128))) {
        $env:WINDOWS_AZURE_CERTIFICATE_NAME = $invalidCertificate
        Assert-ConfigurationFailure 'WINDOWS_AZURE_CERTIFICATE_NAME'
    }
    $env:WINDOWS_AZURE_CERTIFICATE_NAME = 'release-signer'

    foreach ($name in $credentials) {
        [Environment]::SetEnvironmentVariable($name, "fixture-value-for-$name")
    }
    foreach ($name in $credentials) {
        $value = [Environment]::GetEnvironmentVariable($name)
        [Environment]::SetEnvironmentVariable($name, $null)
        Assert-ConfigurationFailure $name
        [Environment]::SetEnvironmentVariable($name, $value)
    }
    Assert-ConfigurationFailure 'AzureSignTool.exe was not found'
    $signerPath = Join-Path $scratch 'AzureSignTool.exe'
    Set-Content -LiteralPath $signerPath -Value 'Configuration-only fixture'
    & $script -Mode configure

    $json = Get-Content -Raw -LiteralPath $configPath
    foreach ($name in $credentials) {
        Assert-Equal ($json -match [regex]::Escape([Environment]::GetEnvironmentVariable($name))) $false 'credential in Tauri configuration'
    }
    $config = ($json | ConvertFrom-Json).bundle.windows
    Assert-Equal $config.signCommand.cmd $signerPath 'Azure binary path with spaces'
    Assert-Equal $config.certificateThumbprint $null 'PFX thumbprint in Azure mode'
    Assert-Equal ($config.signCommand.args -join '|') (
        'sign|-kvm|-kvu|https://test-vault.vault.azure.net|--azure-key-vault-certificate=release-signer|-fd|sha256|-tr|https://timestamp.digicert.com|-td|sha256|%1'
    ) 'structured Azure arguments'
} finally {
    if ($fixtureCertificate) { $fixtureCertificate.Dispose() }
    $rsa.Dispose()
    Pop-Location
    Remove-Item -LiteralPath $scratch -Recurse -Force
    foreach ($name in $environmentNames) {
        [Environment]::SetEnvironmentVariable($name, $savedEnvironment[$name])
    }
}

Write-Host 'Windows signing configuration tests passed.'

# Parse the release entry point without invoking installers or requiring credentials.
$parseErrors = $null
$null = [System.Management.Automation.Language.Parser]::ParseFile(
    (Join-Path $PSScriptRoot 'unsigned-windows.ps1'), [ref]$null, [ref]$parseErrors)
Assert-Equal $parseErrors.Count 0 'unsigned MSI script parse errors'
. "$PSScriptRoot/windows-installer.ps1"

function Assert-Rejected($Check, $Description) {
    try { & $Check } catch { return }
    throw "Accepted unexpected $Description"
}

$unsigned = @{ Status = 'NotSigned'; SignerCertificate = $null; TimeStamperCertificate = $null }
Assert-UnsignedSignature $unsigned
foreach ($status in @('NotTrusted', 'HashMismatch', 'Valid', 'UnknownError')) {
    $changed = $unsigned.Clone()
    $changed.Status = $status
    Assert-Rejected { Assert-UnsignedSignature $changed } 'signature status'
}
foreach ($field in @('SignerCertificate', 'TimeStamperCertificate')) {
    $changed = $unsigned.Clone()
    $changed[$field] = 'present'
    Assert-Rejected { Assert-UnsignedSignature $changed } 'signature metadata'
}

$fixture = @{
    ProductName = '900PDF'
    ProductVersion = '1.0.0'
    ProductLanguage = '1033'
    Manufacturer = 'ninehundredlabs'
    Template = 'x64;1033'
    ProductCode = [Guid]::NewGuid().ToString('B')
    UpgradeCode = '{4BC29612-2320-5387-A7FC-FC4DCF5F671F}'
}
Assert-UnsignedMsiMetadata $fixture '1.0.0'
foreach ($field in $fixture.Keys) {
    $changed = $fixture.Clone()
    $changed[$field] = ''
    Assert-Rejected { Assert-UnsignedMsiMetadata $changed '1.0.0' } "MSI $field"
}
Assert-Rejected { Assert-UnsignedMsiMetadata $fixture '1.0.1' } 'MSI version'
$fixture.UpgradeCode = [Guid]::NewGuid().ToString('B')
Assert-Rejected { Assert-UnsignedMsiMetadata $fixture '1.0.0' } 'MSI upgrade identity'

$shortcut = @{
    TargetPath = Join-Path ([Environment]::SystemDirectory) 'msiexec.exe'
    Arguments = "/x $($fixture.ProductCode)"
}
Assert-MsiUninstallShortcut $shortcut $fixture.ProductCode
foreach ($arguments in @("/i $($fixture.ProductCode)", "/x $($fixture.UpgradeCode)", "$($shortcut.Arguments) /quiet")) {
    $changed = $shortcut.Clone()
    $changed.Arguments = $arguments
    Assert-Rejected { Assert-MsiUninstallShortcut $changed $fixture.ProductCode } 'uninstall arguments'
}
$shortcut.TargetPath = Join-Path $PSScriptRoot 'msiexec.exe'
Assert-Rejected { Assert-MsiUninstallShortcut $shortcut $fixture.ProductCode } 'uninstall target'
Write-Host 'Unsigned Windows package policy checks passed.'
