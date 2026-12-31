# Windows Installer access shared by the signing rehearsal and unsigned release.
Add-Type -TypeDefinition @'
using System.Runtime.InteropServices;

public static class WindowsInstallerState {
    [DllImport("msi.dll", ExactSpelling = true, CharSet = CharSet.Unicode)]
    public static extern int MsiQueryProductStateW(string productCode);
}
'@

function Invoke-Msi($Operation, $MsiPath, $Log, $Property = '') {
    $process = Start-Process msiexec.exe -ArgumentList "$Operation `"$MsiPath`" /qn /norestart /log `"$Log`" $Property" -Wait -PassThru
    if ($process.ExitCode -ne 0) {
        # MSI logs can contain local paths and account names. Report the operation and exit code only.
        throw "Windows Installer $Operation failed (exit $($process.ExitCode))"
    }
}

function Get-MsiProperties($MsiPath, [switch]$IncludeIdentity) {
    $installer = New-Object -ComObject WindowsInstaller.Installer
    $db = $installer.GetType().InvokeMember('OpenDatabase', 'InvokeMethod', $null, $installer, @($MsiPath, 0))
    try {
        $properties = @{}
        $summary = $db.GetType().InvokeMember('SummaryInformation', 'GetProperty', $null, $db, @(0))
        try { $properties.Template = $summary.GetType().InvokeMember('Property', 'GetProperty', $null, $summary, @(7)) }
        finally { $null = [Runtime.InteropServices.Marshal]::FinalReleaseComObject($summary) }
        $names = @('ProductCode', 'ProductVersion')
        if ($IncludeIdentity) { $names += @('ProductName', 'UpgradeCode', 'ProductLanguage', 'Manufacturer') }
        foreach ($name in $names) {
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

function Assert-UnsignedSignature($Signature) {
    # A bad digest or an untrusted rehearsal signer is still a signature.
    if ($Signature.Status -ne 'NotSigned' -or $Signature.SignerCertificate -or $Signature.TimeStamperCertificate) {
        throw 'Expected an unsigned Windows installer or binary'
    }
}

function Assert-UnsignedMsiMetadata($Properties, $Version) {
    $product = [Guid]::ParseExact($Properties.ProductCode, 'B')
    $upgrade = [Guid]::ParseExact($Properties.UpgradeCode, 'B')
    # Tauri derives the manufacturer from the app identifier. Keep the public
    # upgrade identity from "tauri inspect wix-upgrade-code" stable across builds.
    if ($Properties.ProductName -cne '900PDF' -or $Properties.Manufacturer -cne 'ninehundredlabs' -or
        $Properties.ProductVersion -cne ($Version -replace '[-+]', '.') -or
        $Properties.Template -cnotlike 'x64;*' -or $Properties.ProductLanguage -cne '1033' -or
        $upgrade -ne [Guid]'4bc29612-2320-5387-a7fc-fc4dcf5f671f' -or
        $product -eq [Guid]::Empty -or $product -eq $upgrade) {
        throw 'Unexpected Windows Installer product identity, version, architecture or language'
    }
}

function Assert-MsiUninstallShortcut($Shortcut, $ProductCode) {
    $target = Join-Path ([Environment]::SystemDirectory) 'msiexec.exe'
    if ($Shortcut.TargetPath -ine $target -or $Shortcut.Arguments -cne "/x $ProductCode") {
        throw 'Unexpected Windows uninstall shortcut target or product'
    }
}
