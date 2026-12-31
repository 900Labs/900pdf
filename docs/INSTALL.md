# Install 900PDF 1.0.0

Get the file for your computer from the [official release](https://github.com/900Labs/900pdf/releases/tag/v1.0.0). The ZIP and tar archives contain source code. For a desktop app, choose one of the five files below.

| Computer | File |
| --- | --- |
| Windows x64 | `900PDF_1.0.0_windows-x64.msi` |
| Mac with Apple Silicon | `900PDF_1.0.0_macos-arm64.dmg` |
| Mac with Intel processor | `900PDF_1.0.0_macos-x64.dmg` |
| Ubuntu or Debian x64 | `900PDF_1.0.0_linux-x64.deb` |
| Linux x64 with a compatible desktop runtime | `900PDF_1.0.0_linux-x64.AppImage` |

## Check your download

Compare the SHA-256 result for your file with its line in [checksums.txt](https://github.com/900Labs/900pdf/releases/download/v1.0.0/checksums.txt). Open a terminal in the folder containing the file. Use the command for your platform and substitute your exact filename where needed.

**Windows PowerShell**

```powershell
Get-FileHash -Algorithm SHA256 .\900PDF_1.0.0_windows-x64.msi | Format-List Hash
```

**macOS Terminal**

```sh
shasum -a 256 900PDF_1.0.0_macos-arm64.dmg
```

**Linux**

```sh
sha256sum 900PDF_1.0.0_linux-x64.deb
```

Compare all 64 hexadecimal characters, ignoring letter case. If the digest differs, stop and discard the download. A match confirms the file matches the published checksum. It cannot establish publisher identity or protect against a compromise of both the installer and the checksum list.

## Windows

Open the MSI and follow the installer. 900PDF uses the Microsoft Edge WebView2 Runtime. Setup may require internet access if the runtime is missing.

The MSI and application are unsigned. [Windows SmartScreen or Smart App Control](https://learn.microsoft.com/en-us/windows/apps/package-and-deploy/smartscreen-reputation) may warn or block execution. If your device requires a trusted publisher, use an approved build or wait for signed packages. Keep system protections enabled.

## macOS

The minimum system version is macOS 12. In **About This Mac**, look for **Chip** (Apple Silicon) or **Processor** (Intel). Open the matching disk image, drag **900PDF** to **Applications**, eject the image and open the copy in Applications.

The app uses an ad hoc signature and has no Apple Developer ID or notarization. macOS may prevent it from opening. Review [Apple’s guidance for downloaded apps](https://support.apple.com/en-us/102445). Keep Gatekeeper enabled and follow your organization’s policies.

## Linux

The packages use system GTK 3 and WebKitGTK 4.1. Offline container tests cover Ubuntu 22.04 and 24.04 and Debian 12 on x64. These packages have no GPG signature. Use one format.

**Debian package** · Install while online so the package manager can resolve missing dependencies. Then open 900PDF from the applications menu.

```sh
sudo apt install ./900PDF_1.0.0_linux-x64.deb
```

**AppImage** · On a compatible system with FUSE, run the file as your ordinary desktop user.

```sh
chmod +x 900PDF_1.0.0_linux-x64.AppImage
./900PDF_1.0.0_linux-x64.AppImage
```

Without FUSE, place the verified file in an empty directory and run these commands there.

```sh
chmod +x 900PDF_1.0.0_linux-x64.AppImage
./900PDF_1.0.0_linux-x64.AppImage --appimage-extract
./squashfs-root/AppRun
```

## First open

Use a copy of a document. Open it, highlight a sentence and choose **Save As**. Check the saved file in another reader. The app works offline after setup. See the [user guide](../README.md#what-works-today) for optional OCR languages and other workflows.

The [verification record](RELEASE.md#desktop-downloads-for-100) describes the automated checks and remaining test coverage. If an installer is blocked, you can also [build from source](../README.md#quick-start). Report suspected tampering or data loss through the [security policy](../SECURITY.md).
