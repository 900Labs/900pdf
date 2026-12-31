# Package on a fresh Windows runner. Never reuse the signing rehearsal's outputs.
$ErrorActionPreference = 'Stop'
$PSNativeCommandUseErrorActionPreference = $false

function Assert-UnsignedPayload($Executable, $ExpectedHash, $Stage) {
    $root = Split-Path -Parent $Executable
    $files = [ordered]@{
        application = $Executable
        OCR = Join-Path $root '900pdf-ocr.exe'
        PDFium = Join-Path $root 'pdfium/windows-x86_64/pdfium.dll'
    }
    foreach ($name in $files.Keys) {
        $script:phase = "$Stage $name Authenticode check"
        Assert-UnsignedSignature (Get-AuthenticodeSignature -LiteralPath $files[$name])
    }
    $script:phase = "$Stage payload verification"
    # The helper reports static check names. Keep tracebacks and paths private.
    & python -B "$PSScriptRoot/unsigned_windows.py" $Executable $ExpectedHash $Stage 2> $null
    if ($LASTEXITCODE -ne 0) { throw 'Unexpected MSI payload' }
}

$phase = 'runner and build preflight'
try {
    if (-not $IsWindows -or $env:RUNNER_ENVIRONMENT -ne 'github-hosted' -or
        $env:RUNNER_ARCH -ne 'X64' -or $env:TAURI_TARGET -cne 'x86_64-pc-windows-msvc' -or
        $env:RELEASE_TARGET -cne 'windows-x64' -or $env:RELEASE_COMMIT -cnotmatch '\A[a-f0-9]{40}\z' -or
        $env:PDFIUM_STAGING_DIR -cne 'src-tauri/resources/pdfium-bundle') {
        throw 'Expected a fresh hosted Windows x64 build'
    }
    $principal = [Security.Principal.WindowsPrincipal]::new([Security.Principal.WindowsIdentity]::GetCurrent())
    if (-not $principal.IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)) {
        throw 'The hosted runner must support per-machine installation'
    }
    foreach ($name in @('WINDOWS_CERTIFICATE', 'WINDOWS_CERTIFICATE_PASSWORD', 'WINDOWS_CERTIFICATE_SHA256',
            'WINDOWS_SIGNING_MODE', 'WINDOWS_AZURE_VAULT_NAME', 'WINDOWS_AZURE_CERTIFICATE_NAME',
            'AZURE_CLIENT_SECRET', 'TAURI_SIGNING_PRIVATE_KEY', 'TAURI_SIGNING_PRIVATE_KEY_PASSWORD')) {
        if ([Environment]::GetEnvironmentVariable($name)) { throw 'Unexpected signing configuration' }
    }

    . "$PSScriptRoot/windows-installer.ps1"
    $version = & python -B "$PSScriptRoot/verify.py" version $env:RELEASE_TAG 2> $null
    if ($LASTEXITCODE -ne 0 -or "v$version" -cne $env:RELEASE_TAG) { throw 'Incorrect release version' }
    $release = "src-tauri/target/$env:TAURI_TARGET/release"
    $binary = Join-Path $release 'ninehundredpdf.exe'
    $bundle = Join-Path $release 'bundle'
    foreach ($path in @($bundle, (Join-Path $release 'wix'), 'staged', 'src-tauri/tauri.windows.signing.json',
            (Join-Path $env:RUNNER_TEMP '900pdf-windows-signing.pfx'))) {
        if (Test-Path -LiteralPath $path) { throw 'Expected a fresh build directory' }
    }
    Assert-UnsignedSignature (Get-AuthenticodeSignature -LiteralPath $binary)
    $phase = 'pre-bundle MSI marker verification'
    $expectedHash = & python -B "$PSScriptRoot/unsigned_windows.py" expected-hash $binary 2> $null
    if ($LASTEXITCODE -ne 0 -or $expectedHash -cnotmatch '\A[a-f0-9]{64}\z') {
        throw 'Could not derive the expected MSI application hash'
    }

    $phase = 'unsigned MSI bundling'
    & npm.cmd run tauri bundle -- --target $env:TAURI_TARGET --bundles msi *> $null
    if ($LASTEXITCODE -ne 0) { throw 'Tauri MSI bundling failed' }
    $phase = 'installer signature, product and architecture checks'
    $packages = @(Get-ChildItem -LiteralPath (Join-Path $bundle 'msi') -Filter '*.msi' -File -Force)
    if ($packages.Count -ne 1 -or $packages[0].LinkType -or
        $packages[0].Length -le 0 -or $packages[0].Length -gt 60MB -or
        $packages[0].Name -cnotlike "900PDF_${version}_x64*.msi") {
        throw 'Expected a single unsigned x64 MSI'
    }
    $msi = $packages[0].FullName
    $digest = (Get-FileHash -LiteralPath $msi -Algorithm SHA256).Hash
    Assert-UnsignedSignature (Get-AuthenticodeSignature -LiteralPath $msi)
    $properties = Get-MsiProperties $msi -IncludeIdentity
    Assert-UnsignedMsiMetadata $properties $version
    $product = $properties.ProductCode
    if ([WindowsInstallerState]::MsiQueryProductStateW($product) -ne -1) { throw 'Already installed' }

    $scratch = Join-Path $env:RUNNER_TEMP "900pdf-msi-$([Guid]::NewGuid())"
    New-Item -ItemType Directory -Path $scratch | Out-Null
    try {
        $phase = 'administrative extraction'
        $extracted = Join-Path $scratch 'extracted files'
        Invoke-Msi '/a' $msi (Join-Path $scratch 'extract.log') "TARGETDIR=`"$extracted`""
        $phase = 'extracted application lookup'
        $apps = @(Get-ChildItem -LiteralPath $extracted -Recurse -Filter 'ninehundredpdf.exe' -File)
        if ($apps.Count -ne 1) { throw 'Expected a single application' }
        Assert-UnsignedPayload $apps[0].FullName $expectedHash 'extracted'

        $install = Join-Path $scratch 'installed files'
        $app = Join-Path $install 'ninehundredpdf.exe'
        try {
            $phase = 'installation and installed byte checks'
            Invoke-Msi '/i' $msi (Join-Path $scratch 'install.log') "INSTALLDIR=`"$install`""
            if ([WindowsInstallerState]::MsiQueryProductStateW($product) -ne 5) { throw 'Missing registration' }
            Assert-UnsignedPayload $app $expectedHash 'installed'
            $phase = 'uninstall shortcut target and product code'
            # WScript reads the existing link. Never run or save the shortcut.
            $shell = New-Object -ComObject WScript.Shell
            try {
                $shortcut = $shell.CreateShortcut((Join-Path $install 'Uninstall 900PDF.lnk'))
                try { Assert-MsiUninstallShortcut $shortcut $product }
                finally { $null = [Runtime.InteropServices.Marshal]::FinalReleaseComObject($shortcut) }
            } finally {
                $null = [Runtime.InteropServices.Marshal]::FinalReleaseComObject($shell)
            }
            $phase = 'installed text export and offline OCR'
            & python -B "$PSScriptRoot/smoke_packaged_export.py" $app windows-x64 *> $null
            if ($LASTEXITCODE -ne 0) { throw 'Installed workflow failed' }
        } finally {
            if ([WindowsInstallerState]::MsiQueryProductStateW($product) -ne -1) {
                Invoke-Msi '/x' $msi (Join-Path $scratch 'uninstall.log')
            }
        }
        $phase = 'uninstall verification'
        if ([WindowsInstallerState]::MsiQueryProductStateW($product) -ne -1 -or
            ((Test-Path -LiteralPath $install) -and (Get-ChildItem -LiteralPath $install -Force))) {
            throw 'Windows Installer registration or application files remain'
        }
    } finally {
        Remove-Item -LiteralPath $scratch -Recurse -Force
    }

    $phase = 'verified MSI staging'
    New-Item -ItemType Directory -Path 'staged' | Out-Null
    try {
        $destination = "staged/900PDF_${version}_windows-x64.msi"
        Copy-Item -LiteralPath $msi -Destination $destination
        if ((Get-FileHash -LiteralPath $destination -Algorithm SHA256).Hash -cne $digest) {
            throw 'Installer changed after inspection'
        }
    } catch {
        Remove-Item -LiteralPath 'staged' -Recurse -Force
        throw
    }
    Write-Host "Verified unsigned Windows x64 MSI v$version, installed files, export, OCR and removal."
} catch {
    # Never emit MSI logs, exception details, captured output or runner paths.
    [Console]::Error.WriteLine("Unsigned Windows package verification failed during $phase.")
    exit 1
}
