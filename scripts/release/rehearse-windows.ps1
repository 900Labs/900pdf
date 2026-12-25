# Use only on a fresh GitHub-hosted Windows x64 runner with the release executable built.
$ErrorActionPreference = 'Stop'
$PSNativeCommandUseErrorActionPreference = $false
if (-not $IsWindows -or $env:RUNNER_ENVIRONMENT -ne 'github-hosted' -or
    $env:RUNNER_ARCH -ne 'X64' -or $env:TAURI_TARGET -ne 'x86_64-pc-windows-msvc') {
    throw 'Windows signing rehearsal requires a disposable GitHub-hosted Windows x64 runner'
}
if ($env:WINDOWS_CERTIFICATE -or $env:WINDOWS_CERTIFICATE_PASSWORD -or $env:AZURE_CLIENT_SECRET) {
    throw 'Windows signing rehearsal requires a job without release credentials'
}
$principal = [Security.Principal.WindowsPrincipal]::new([Security.Principal.WindowsIdentity]::GetCurrent())
if (-not $principal.IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)) {
    throw 'The Windows MSI rehearsal requires the hosted runner administrator for per-machine installation'
}

$version = & python -B scripts/release/verify.py version $env:RELEASE_TAG
if ($LASTEXITCODE -ne 0) { throw 'Release version check failed' }

$targetRoot = 'src-tauri/target'
$releaseDir = Join-Path $targetRoot "$env:TAURI_TARGET/release"
$binary = Join-Path $releaseDir 'ninehundredpdf.exe'
$sidecar = "src-tauri/binaries/900pdf-ocr-$env:TAURI_TARGET.exe"
$staging = 'src-tauri/resources/pdfium-bundle'
$bundle = Join-Path $releaseDir 'bundle'
$wix = Join-Path $releaseDir 'wix'
$tools = Join-Path $targetRoot '.tauri'
$configPath = 'src-tauri/tauri.windows.signing.json'
$pfxPath = Join-Path $env:RUNNER_TEMP '900pdf-windows-signing.pfx'
foreach ($path in @($bundle, $wix, $tools, $configPath, $pfxPath)) {
    if (Test-Path -LiteralPath $path) { throw "Rehearsal requires a fresh build directory. Found $path" }
}
if (-not (Test-Path -LiteralPath $binary -PathType Leaf)) { throw 'Run the Windows x64 no-bundle release build first' }
if (-not (Test-Path -LiteralPath $sidecar -PathType Leaf)) { throw 'Stage the Windows x64 OCR executable before rehearsal' }
if ($env:PDFIUM_STAGING_DIR -cne $staging -or -not (Test-Path -LiteralPath $staging -PathType Container)) {
    throw "Set PDFIUM_STAGING_DIR to $staging for the no-bundle build and rehearsal"
}

# Use the standard Authenticode policy and inspect its exact return code. This avoids
# trusting the generated root or treating a digest or signature failure as an expected rejection.
Add-Type -TypeDefinition @'
using System;
using System.Runtime.InteropServices;

public static class RehearsalWinTrust {
    [StructLayout(LayoutKind.Sequential)]
    private struct FileInfo {
        public uint Size;
        public IntPtr Path, File, Subject;
    }

    [StructLayout(LayoutKind.Sequential)]
    private struct TrustData {
        public uint Size;
        public IntPtr Policy, Client;
        public uint UI, Revocation, Choice;
        public IntPtr Subject;
        public uint StateAction;
        public IntPtr StateData, URL;
        public uint Flags, UIContext;
        public IntPtr SignatureSettings;
    }

    [DllImport("wintrust.dll", ExactSpelling = true)]
    private static extern uint WinVerifyTrust(IntPtr window, ref Guid action, ref TrustData data);

    [DllImport("msi.dll", ExactSpelling = true, CharSet = CharSet.Unicode)]
    public static extern int MsiQueryProductStateW(string productCode);

    public static uint Verify(string path) {
        var action = new Guid("00AAC56B-CD44-11D0-8CC2-00C04FC295EE");
        var file = new FileInfo { Size = (uint)Marshal.SizeOf<FileInfo>() };
        IntPtr subject = Marshal.AllocHGlobal(Marshal.SizeOf<FileInfo>());
        try {
            file.Path = Marshal.StringToCoTaskMemUni(path);
            Marshal.StructureToPtr(file, subject, false);
            var data = new TrustData {
                Size = (uint)Marshal.SizeOf<TrustData>(),
                UI = 2, Choice = 1, Subject = subject, Flags = 0x1000
            };
            return WinVerifyTrust(new IntPtr(-1), ref action, ref data);
        } finally {
            Marshal.FreeCoTaskMem(file.Path);
            Marshal.FreeHGlobal(subject);
        }
    }
}
'@

function Assert-RehearsalSignature($Path, $Fingerprint) {
    $result = '{0:X8}' -f [RehearsalWinTrust]::Verify($Path)
    if ($result -ne '800B0109') { throw "Expected untrusted rehearsal signer on $Path (WinVerifyTrust $result)" }
    $signature = Get-AuthenticodeSignature -LiteralPath $Path
    if ($signature.SignatureType -ne 'Authenticode' -or -not $signature.SignerCertificate -or
        $signature.SignerCertificate.GetCertHashString([Security.Cryptography.HashAlgorithmName]::SHA256) -ne $Fingerprint -or
        $signature.TimeStamperCertificate) {
        throw "Unexpected signer or timestamp on $Path"
    }
}

function Invoke-Msi($Operation, $MsiPath, $Log, $Property = '') {
    $process = Start-Process msiexec.exe -ArgumentList "$Operation `"$MsiPath`" /qn /norestart /log `"$Log`" $Property" -Wait -PassThru
    if ($process.ExitCode -ne 0) {
        if (Test-Path -LiteralPath $Log) { Get-Content -LiteralPath $Log -Tail 80 | Out-Host }
        throw "Windows Installer $Operation failed (exit $($process.ExitCode))"
    }
}

function Get-MsiProperties($MsiPath) {
    $installer = New-Object -ComObject WindowsInstaller.Installer
    $db = $installer.GetType().InvokeMember('OpenDatabase', 'InvokeMethod', $null, $installer, @($MsiPath, 0))
    try {
        $properties = @{}
        $summary = $db.GetType().InvokeMember('SummaryInformation', 'GetProperty', $null, $db, @(0))
        try { $properties.Template = $summary.GetType().InvokeMember('Property', 'GetProperty', $null, $summary, @(7)) }
        finally { $null = [Runtime.InteropServices.Marshal]::FinalReleaseComObject($summary) }
        foreach ($name in @('ProductCode', 'ProductVersion')) {
            $query = 'SELECT `Value` FROM `Property` WHERE `Property` = ''{0}''' -f $name
            $view = $db.GetType().InvokeMember('OpenView', 'InvokeMethod', $null, $db, @($query))
            try {
                $null = $view.GetType().InvokeMember('Execute', 'InvokeMethod', $null, $view, $null)
                $record = $view.GetType().InvokeMember('Fetch', 'InvokeMethod', $null, $view, $null)
                try { $properties[$name] = $record.GetType().InvokeMember('StringData', 'GetProperty', $null, $record, @(1)) }
                finally { $null = [Runtime.InteropServices.Marshal]::FinalReleaseComObject($record) }
            } finally {
                $null = $view.GetType().InvokeMember('Close', 'InvokeMethod', $null, $view, $null)
                $null = [Runtime.InteropServices.Marshal]::FinalReleaseComObject($view)
            }
        }
        return $properties
    } finally {
        $null = [Runtime.InteropServices.Marshal]::FinalReleaseComObject($db)
        $null = [Runtime.InteropServices.Marshal]::FinalReleaseComObject($installer)
    }
}

$id = [Guid]::NewGuid().ToString('N')
$scratch = Join-Path $env:RUNNER_TEMP "900pdf-windows-rehearsal-$id"
$binaryBackup = Join-Path $scratch 'unsigned.exe'
$sidecarBackup = Join-Path $scratch 'unsigned-ocr.exe'
$stagingBackup = Join-Path $scratch 'unsigned-pdfium'
$envNames = @('WINDOWS_CERTIFICATE', 'WINDOWS_CERTIFICATE_PASSWORD', 'WINDOWS_CERTIFICATE_SHA256', 'WINDOWS_SIGNING_MODE')
$oldEnv = @{}
foreach ($name in $envNames) { $oldEnv[$name] = [Environment]::GetEnvironmentVariable($name) }
$certPath = $null
New-Item -ItemType Directory -Path $scratch | Out-Null
try {
    Copy-Item -LiteralPath $binary -Destination $binaryBackup
    # Tauri signs the externalBin input in place. Restore it after the rehearsal.
    Copy-Item -LiteralPath $sidecar -Destination $sidecarBackup
    Move-Item -LiteralPath $staging -Destination $stagingBackup
    $certificate = New-SelfSignedCertificate -Type CodeSigningCert -Subject "CN=900PDF CI rehearsal $id" `
        -CertStoreLocation 'Cert:\CurrentUser\My' -KeyAlgorithm RSA -KeyLength 2048 -HashAlgorithm SHA256 `
        -KeyExportPolicy Exportable -NotAfter (Get-Date).AddHours(4)
    $certPath = "Cert:\CurrentUser\My\$($certificate.Thumbprint)"
    $fingerprint = $certificate.GetCertHashString([Security.Cryptography.HashAlgorithmName]::SHA256)
    $password = [Guid]::NewGuid().ToString('N')
    $env:WINDOWS_SIGNING_MODE = 'pfx'
    $env:WINDOWS_CERTIFICATE_SHA256 = $fingerprint
    $env:WINDOWS_CERTIFICATE_PASSWORD = $password
    $env:WINDOWS_CERTIFICATE = [Convert]::ToBase64String($certificate.Export('Pkcs12', $password))
    Remove-Item -LiteralPath $certPath -DeleteKey
    $certificate.Dispose()

    & "$PSScriptRoot/windows.ps1" -Mode configure
    $env:WINDOWS_CERTIFICATE = $null
    $env:WINDOWS_CERTIFICATE_PASSWORD = $null

    # Keep the PFX signing path and run offline with respect to the timestamp service.
    $config = Get-Content -LiteralPath $configPath -Raw | ConvertFrom-Json -AsHashtable
    $config.bundle.windows.timestampUrl = $null
    $config.bundle.windows.tsp = $false
    $config.bundle.useLocalToolsDir = $true
    $config | ConvertTo-Json -Depth 10 | Set-Content -LiteralPath $configPath -Encoding utf8
    & npm.cmd run tauri bundle -- --target $env:TAURI_TARGET --bundles msi --config $configPath
    if ($LASTEXITCODE -ne 0) { throw 'Tauri could not sign and bundle the rehearsal MSI' }
    $packages = @(Get-ChildItem -LiteralPath (Join-Path $bundle 'msi') -Filter '*.msi' -File)
    if ($packages.Count -ne 1) { throw 'Expected exactly one rehearsal MSI' }
    $msi = $packages[0].FullName
    Assert-RehearsalSignature $msi $fingerprint

    $rejected = $false
    try { & "$PSScriptRoot/windows.ps1" -Mode verify -Installer $msi -Scratch $scratch -Version $version }
    catch {
        if ($_.Exception.Message -notlike 'SignTool did not verify *') { throw }
        $rejected = $true
    }
    if (-not $rejected) { throw 'The release verifier accepted the rehearsal MSI' }

    $properties = Get-MsiProperties $msi
    if ($properties.ProductVersion -ne ($version -replace '[-+]', '.')) { throw 'Unexpected MSI ProductVersion' }
    if ($properties.Template -notlike 'x64;*') { throw 'MSI template does not target x64' }
    $product = $properties.ProductCode
    if ([RehearsalWinTrust]::MsiQueryProductStateW($product) -ne -1) { throw 'This MSI product is already registered' }

    $extracted = Join-Path $scratch 'extracted files'
    Invoke-Msi '/a' $msi (Join-Path $scratch 'extract.log') "TARGETDIR=`"$extracted`""
    $app = @(Get-ChildItem -LiteralPath $extracted -Recurse -Filter 'ninehundredpdf.exe' -File)
    if ($app.Count -ne 1) { throw 'Expected exactly one application executable in the MSI' }
    $app = $app[0]
    $dll = Join-Path $app.DirectoryName 'pdfium/windows-x86_64/pdfium.dll'
    Assert-RehearsalSignature $app.FullName $fingerprint
    Assert-RehearsalSignature $dll $fingerprint
    Assert-RehearsalSignature (Join-Path $app.DirectoryName '900pdf-ocr.exe') $fingerprint

    $install = Join-Path $scratch 'installed files'
    try {
        Invoke-Msi '/i' $msi (Join-Path $scratch 'install.log') "INSTALLDIR=`"$install`""
        if ([RehearsalWinTrust]::MsiQueryProductStateW($product) -ne 5) { throw 'MSI did not register the installed application' }
        @'
import sys
from pathlib import Path
sys.path.insert(0, 'scripts/release')
from verify import check_size, files_below, require, require_binary_arch, sha256, verify_ocr, verify_pdfium

msi, app, installed = map(Path, sys.argv[1:4])
version = sys.argv[4]
label = 'windows-x64'
check_size(msi)
msi_version = version.replace('-', '.').replace('+', '.')
require(msi.name.startswith((f'900PDF_{version}_', f'900PDF_{msi_version}_')), 'Wrong MSI filename version')
require_binary_arch(app, label)
pdfium = verify_pdfium(app.parent / 'pdfium', label, signed=True)
require_binary_arch(pdfium, label)
expected = files_below(app.parent / 'pdfium')
actual = files_below(installed / 'pdfium')
require(actual.keys() == expected.keys(), 'Unexpected installed PDFium paths')
for path in expected:
    require(sha256(actual[path]) == sha256(expected[path]), f'Installed PDFium bytes differ: {path}')
require(sha256(installed / app.name) == sha256(app), 'Installed executable bytes differ')
extracted_ocr = verify_ocr(app, app.parent / 'ocr', label)
installed_ocr = verify_ocr(installed / app.name, installed / 'ocr', label)
require(sha256(installed_ocr) == sha256(extracted_ocr), 'Installed OCR executable bytes differ')
print(f'Checked {msi.name} ({msi.stat().st_size:,} bytes), x64 executable, PDFium and OCR, notices and installed files')
print(f'MSI SHA-256: {sha256(msi)}')
'@ | & python -B - $msi $app.FullName $install $version
        if ($LASTEXITCODE -ne 0) { throw 'MSI package or installed-file verification failed' }
        & python -B "$PSScriptRoot/smoke_packaged_export.py" (Join-Path $install $app.Name) windows-x64
        if ($LASTEXITCODE -ne 0) { throw 'Installed 900PDF text export or offline OCR failed' }
    } finally {
        if ([RehearsalWinTrust]::MsiQueryProductStateW($product) -ne -1) {
            Invoke-Msi '/x' $msi (Join-Path $scratch 'uninstall.log')
        }
    }
    if ([RehearsalWinTrust]::MsiQueryProductStateW($product) -ne -1 -or
        (Test-Path -LiteralPath (Join-Path $install 'ninehundredpdf.exe')) -or
        (Test-Path -LiteralPath (Join-Path $install '900pdf-ocr.exe')) -or
        (Test-Path -LiteralPath (Join-Path $install 'ocr')) -or
        (Test-Path -LiteralPath (Join-Path $install 'pdfium'))) {
        throw 'Application registration or files remain after uninstall'
    }
    Write-Host 'Windows signing rehearsal passed. The release verifier rejected the disposable signer.'
} finally {
    foreach ($name in $envNames) { [Environment]::SetEnvironmentVariable($name, $oldEnv[$name]) }
    if ($certPath -and (Test-Path -LiteralPath $certPath)) { Remove-Item -LiteralPath $certPath -DeleteKey }
    foreach ($path in @($bundle, $wix, $tools, $configPath, $pfxPath)) {
        if (Test-Path -LiteralPath $path) { Remove-Item -LiteralPath $path -Recurse -Force }
    }
    if (Test-Path -LiteralPath $stagingBackup) {
        if (Test-Path -LiteralPath $staging) { Remove-Item -LiteralPath $staging -Recurse -Force }
        Move-Item -LiteralPath $stagingBackup -Destination $staging
    }
    if (Test-Path -LiteralPath $binaryBackup) { Copy-Item -LiteralPath $binaryBackup -Destination $binary -Force }
    if (Test-Path -LiteralPath $sidecarBackup) { Copy-Item -LiteralPath $sidecarBackup -Destination $sidecar -Force }
    Remove-Item -LiteralPath $scratch -Recurse -Force
}
