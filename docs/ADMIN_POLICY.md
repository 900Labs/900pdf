# Admin Policy

900PDF stays offline-first in managed installs. A school, government office, or
other administrator can place a local `admin-policy.json` file in the app data
directory to make the locked defaults explicit.

The policy file is read from local disk only. It does not enable remote policy
fetching, telemetry, update polling, or plugin code execution.

## Location

900PDF looks for:

```text
<app data directory>/admin-policy.json
```

The same app data directory also owns local plugin discovery:

```text
<app data directory>/plugins/<plugin-id>/manifest.json
```

If no policy file exists, 900PDF uses built-in locked defaults.

## Locked Defaults

The built-in policy is:

```json
{
  "version": 1,
  "managed": false,
  "networkDisabled": true,
  "allowedPaths": {
    "mode": "appDataOnly",
    "paths": [],
    "locked": true
  },
  "ocrAvailability": {
    "enabled": false,
    "locked": true
  },
  "signingPolicy": {
    "requireSignedReleases": true,
    "requireSignedPlugins": true,
    "allowUnsignedPlugins": false,
    "locked": true
  },
  "updatePolicy": {
    "mode": "manualOnly",
    "automaticChecks": false,
    "locked": true
  },
  "pluginPolicy": {
    "runtimeEnabled": false,
    "executionAllowed": false,
    "allowedPluginIds": [],
    "allowedCapabilities": [],
    "locked": true
  }
}
```

Policy files cannot enable network access or automatic update checks. Managed
policy files are enforced at native command boundaries where Sprint 12 has a
direct path or feature toggle: file open/save paths, OCR export output paths, and
OCR command availability.

## Plugin Proof Of Concept

Sprint 12 implements manifest discovery and policy validation only. The runtime:

- reads `manifest.json` files from the local plugins directory;
- validates plugin identity, main path, API version fields, and declared
  capabilities;
- blocks every plugin by default;
- identifies an allowlisted manifest only when `runtimeEnabled`,
  `executionAllowed`, `allowedPluginIds`, and `allowedCapabilities` all permit
  it;
- still blocks allowlisted manifests when signed-plugin verification is required,
  because signature verification is not implemented yet;
- never executes plugin JavaScript.

Supported manifest capabilities are:

```text
document.read
document.write
annotations.read
annotations.write
ui.toolbar
ui.sidebar
ui.menu
storage.read
storage.write
export
```

There is intentionally no network capability.
