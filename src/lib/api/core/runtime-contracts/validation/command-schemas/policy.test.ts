import { describe, expect, it } from 'vitest'
import { POLICY_COMMAND_SCHEMAS } from './policy.js'

const lockedPolicy = {
  version: 1,
  managed: false,
  networkDisabled: true,
  allowedPaths: { mode: 'appDataOnly', paths: [], locked: true },
  ocrAvailability: { enabled: false, locked: true },
  signingPolicy: {
    requireSignedReleases: true,
    requireSignedPlugins: true,
    allowUnsignedPlugins: false,
    locked: true,
  },
  updatePolicy: { mode: 'manualOnly', automaticChecks: false, locked: true },
  pluginPolicy: {
    runtimeEnabled: false,
    executionAllowed: false,
    allowedPluginIds: [],
    allowedCapabilities: [],
    locked: true,
  },
}

describe('api/runtime-contracts/validation/command-schemas/policy', () => {
  it('validates locked admin policy status results', () => {
    const schema = POLICY_COMMAND_SCHEMAS.get_admin_policy_status

    expect(
      schema.result({
        source: 'builtInLockedDefaults',
        path: '/tmp/admin-policy.json',
        effectivePolicy: lockedPolicy,
      })
    ).toBe(true)
    expect(
      schema.result({
        source: 'remotePolicy',
        path: '/tmp/admin-policy.json',
        effectivePolicy: lockedPolicy,
      })
    ).toBe(false)
  })

  it('validates manifest-only plugin runtime inspection results', () => {
    const schema = POLICY_COMMAND_SCHEMAS.inspect_plugin_runtime

    expect(
      schema.result({
        pluginsDir: '/tmp/plugins',
        runtimeEnabled: false,
        executionAllowed: false,
        supportedCapabilities: ['document.read', 'ui.sidebar'],
        entries: [
          {
            directoryName: 'example',
            manifestPath: '/tmp/plugins/example/manifest.json',
            status: 'blockedByRuntime',
            explicitlyAllowed: false,
            willExecute: false,
            reason: 'Plugin runtime is disabled by policy defaults',
            manifest: {
              id: 'com.example.plugin',
              name: 'Example',
              version: '1.0.0',
              description: 'Example plugin.',
              author: '900 Labs',
              license: 'Apache-2.0',
              ninehundredpdfApiVersion: '1',
              min900pdfVersion: '1.0.0',
              main: 'index.js',
              capabilities: ['document.read', 'ui.sidebar'],
            },
          },
        ],
      })
    ).toBe(true)

    expect(
      schema.result({
        pluginsDir: '/tmp/plugins',
        runtimeEnabled: true,
        executionAllowed: true,
        supportedCapabilities: ['document.read', 'ui.sidebar'],
        entries: [
          {
            directoryName: 'example',
            manifestPath: '/tmp/plugins/example/manifest.json',
            status: 'validatedManifestBlocked',
            explicitlyAllowed: false,
            willExecute: false,
            reason: 'Plugin manifest is allowlisted, but signature verification is unavailable',
            manifest: {
              id: 'com.example.plugin',
              name: 'Example',
              version: '1.0.0',
              description: 'Example plugin.',
              author: '900 Labs',
              license: 'Apache-2.0',
              ninehundredpdfApiVersion: '1',
              min900pdfVersion: '1.0.0',
              main: 'index.js',
              capabilities: ['document.read', 'ui.sidebar'],
            },
          },
        ],
      })
    ).toBe(true)

    expect(
      schema.result({
        pluginsDir: '/tmp/plugins',
        runtimeEnabled: true,
        executionAllowed: true,
        supportedCapabilities: ['network'],
        entries: [],
      })
    ).toBe(false)
  })
})
