import type { ApiCommandResult } from '../../../../contracts/commands/index.js'
import {
  PLUGIN_CAPABILITIES,
  type AllowedPathsPolicy,
  type OcrAvailabilityPolicy,
  type PluginManifestSummary,
  type PluginPolicy,
  type PluginRuntimeEntry,
  type SigningPolicy,
  type UpdatePolicy,
} from '../../../../contracts/commands/policy.js'
import {
  hasStrictShape,
  isArrayOf,
  isBoolean,
  isNumber,
  isOneOf,
  isString,
  isUndefined,
} from '../../guards.js'
import { schemaFor, type DomainCommandSchemas } from '../shared/command-schema-builder.js'

const isPluginCapability = isOneOf(...PLUGIN_CAPABILITIES)
const isStringArray = (value: unknown): value is string[] => isArrayOf(value, isString)
const isPluginCapabilityArray = (value: unknown): value is (typeof PLUGIN_CAPABILITIES)[number][] =>
  isArrayOf(value, isPluginCapability)

function isAllowedPathsPolicy(value: unknown): value is AllowedPathsPolicy {
  return hasStrictShape(value, {
    mode: isOneOf('appDataOnly', 'explicitAllowlist'),
    paths: isStringArray,
    locked: isBoolean,
  })
}

function isOcrAvailabilityPolicy(value: unknown): value is OcrAvailabilityPolicy {
  return hasStrictShape(value, {
    enabled: isBoolean,
    locked: isBoolean,
  })
}

function isSigningPolicy(value: unknown): value is SigningPolicy {
  return hasStrictShape(value, {
    requireSignedReleases: isBoolean,
    requireSignedPlugins: isBoolean,
    allowUnsignedPlugins: isBoolean,
    locked: isBoolean,
  })
}

function isUpdatePolicy(value: unknown): value is UpdatePolicy {
  return hasStrictShape(value, {
    mode: isOneOf('manualOnly', 'disabled'),
    automaticChecks: isBoolean,
    locked: isBoolean,
  })
}

function isPluginPolicy(value: unknown): value is PluginPolicy {
  return hasStrictShape(value, {
    runtimeEnabled: isBoolean,
    executionAllowed: isBoolean,
    allowedPluginIds: isStringArray,
    allowedCapabilities: isPluginCapabilityArray,
    locked: isBoolean,
  })
}

function isAdminPolicy(
  value: unknown
): value is ApiCommandResult<'get_admin_policy_status'>['effectivePolicy'] {
  return hasStrictShape(value, {
    version: isNumber,
    managed: isBoolean,
    networkDisabled: isBoolean,
    allowedPaths: isAllowedPathsPolicy,
    ocrAvailability: isOcrAvailabilityPolicy,
    signingPolicy: isSigningPolicy,
    updatePolicy: isUpdatePolicy,
    pluginPolicy: isPluginPolicy,
  })
}

function isAdminPolicyStatus(value: unknown): value is ApiCommandResult<'get_admin_policy_status'> {
  return hasStrictShape(value, {
    source: isOneOf('builtInLockedDefaults', 'localPolicyFile'),
    path: isString,
    effectivePolicy: isAdminPolicy,
  })
}

function isPluginManifestSummary(value: unknown): value is PluginManifestSummary {
  return hasStrictShape(value, {
    id: isString,
    name: isString,
    version: isString,
    description: isString,
    author: isString,
    license: isString,
    ninehundredpdfApiVersion: isString,
    min900pdfVersion: isString,
    main: isString,
    capabilities: isPluginCapabilityArray,
  })
}

function isPluginRuntimeEntry(value: unknown): value is PluginRuntimeEntry {
  return hasStrictShape(value, {
    directoryName: isString,
    manifestPath: isString,
    status: isOneOf(
      'invalidManifest',
      'blockedByRuntime',
      'blockedByPolicy',
      'validatedManifestBlocked'
    ),
    explicitlyAllowed: isBoolean,
    willExecute: isBoolean,
    reason: isString,
    manifest: (
      entry
    ): entry is ApiCommandResult<'inspect_plugin_runtime'>['entries'][number]['manifest'] =>
      entry === null || isPluginManifestSummary(entry),
  })
}

function isPluginRuntimeInspection(
  value: unknown
): value is ApiCommandResult<'inspect_plugin_runtime'> {
  return hasStrictShape(value, {
    pluginsDir: isString,
    runtimeEnabled: isBoolean,
    executionAllowed: isBoolean,
    supportedCapabilities: isPluginCapabilityArray,
    entries: (value): value is PluginRuntimeEntry[] => isArrayOf(value, isPluginRuntimeEntry),
  })
}

export const POLICY_COMMAND_SCHEMAS = {
  get_admin_policy_status: schemaFor<'get_admin_policy_status'>(isUndefined, isAdminPolicyStatus),
  inspect_plugin_runtime: schemaFor<'inspect_plugin_runtime'>(
    isUndefined,
    isPluginRuntimeInspection
  ),
} as const satisfies DomainCommandSchemas<'policy'>
