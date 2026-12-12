import {
  API_COMMAND_LIST,
  API_COMMAND_MANIFEST,
  type ApiCommandName,
  type ApiDomainName,
} from '../../../contracts/commands/index.js'
import { createRuntimeValidationError } from '../guards.js'
import type { CommandRuntimeSchema, CommandRuntimeSchemas } from '../types.js'
import { ANNOTATION_COMMAND_SCHEMAS } from './command-schemas/annotations.js'
import { BOOKMARK_COMMAND_SCHEMAS } from './command-schemas/bookmarks.js'
import { PDF_COMMAND_SCHEMAS } from './command-schemas/pdf.js'
import { POLICY_COMMAND_SCHEMAS } from './command-schemas/policy.js'
import { SETTINGS_COMMAND_SCHEMAS } from './command-schemas/settings.js'
import type { CommandSchemaDomainManifest } from './shared/command-schema-builder.js'

export const COMMAND_SCHEMA_MANIFEST = {
  domains: {
    pdf: PDF_COMMAND_SCHEMAS,
    annotations: ANNOTATION_COMMAND_SCHEMAS,
    bookmarks: BOOKMARK_COMMAND_SCHEMAS,
    settings: SETTINGS_COMMAND_SCHEMAS,
    policy: POLICY_COMMAND_SCHEMAS,
  },
} as const satisfies { readonly domains: CommandSchemaDomainManifest }

export const COMMAND_SCHEMAS: CommandRuntimeSchemas = Object.freeze({
  ...COMMAND_SCHEMA_MANIFEST.domains.pdf,
  ...COMMAND_SCHEMA_MANIFEST.domains.annotations,
  ...COMMAND_SCHEMA_MANIFEST.domains.bookmarks,
  ...COMMAND_SCHEMA_MANIFEST.domains.settings,
  ...COMMAND_SCHEMA_MANIFEST.domains.policy,
})

let runtimeSchemaHandshakeValidated = false

function getSchemaCommandList(): ApiCommandName[] {
  return Object.keys(COMMAND_SCHEMAS) as ApiCommandName[]
}

function getSchemaDomainMap(
  domain: ApiDomainName
): Partial<Record<ApiCommandName, CommandRuntimeSchema>> {
  return COMMAND_SCHEMA_MANIFEST.domains[domain] as Partial<
    Record<ApiCommandName, CommandRuntimeSchema>
  >
}

function assertDomainSchemaHandshake(
  domain: ApiDomainName,
  commands: readonly ApiCommandName[],
  schemas: Partial<Record<ApiCommandName, CommandRuntimeSchema>>
): void {
  const schemaCommands = Object.keys(schemas) as ApiCommandName[]
  const manifestCommands = new Set<ApiCommandName>(commands)

  for (const command of commands) {
    if (!(command in schemas)) {
      throw createRuntimeValidationError(
        `Runtime contract schema missing command from ${domain} manifest: ${command}`,
        {
          kind: 'schema_missing_domain_manifest_command',
          domain,
          command,
        }
      )
    }
  }

  for (const command of schemaCommands) {
    if (!manifestCommands.has(command)) {
      throw createRuntimeValidationError(
        `Runtime contract schema defines unknown ${domain} manifest command: ${command}`,
        {
          kind: 'schema_unknown_domain_manifest_command',
          domain,
          command,
        }
      )
    }
  }
}

export function assertRuntimeSchemaHandshake(): void {
  if (runtimeSchemaHandshakeValidated) {
    return
  }

  const manifestCommands = new Set<ApiCommandName>(API_COMMAND_LIST)
  const schemaCommands = getSchemaCommandList()

  for (const command of manifestCommands) {
    if (!(command in COMMAND_SCHEMAS)) {
      throw createRuntimeValidationError(
        `Runtime contract schema missing command from manifest: ${command}`,
        {
          kind: 'schema_missing_manifest_command',
          command,
        }
      )
    }
  }

  for (const command of schemaCommands) {
    if (!manifestCommands.has(command)) {
      throw createRuntimeValidationError(
        `Runtime contract schema defines unknown manifest command: ${command}`,
        {
          kind: 'schema_unknown_manifest_command',
          command,
        }
      )
    }
  }

  for (const [domain, commands] of Object.entries(API_COMMAND_MANIFEST.domains)) {
    if (commands.length < 1) {
      throw createRuntimeValidationError(
        `Runtime contract manifest domain has no commands: ${domain}`,
        {
          kind: 'manifest_domain_without_commands',
          domain,
        }
      )
    }

    assertDomainSchemaHandshake(
      domain as ApiDomainName,
      commands as readonly ApiCommandName[],
      getSchemaDomainMap(domain as ApiDomainName)
    )
  }

  runtimeSchemaHandshakeValidated = true
}

export function getCommandSchema<C extends ApiCommandName>(command: C): CommandRuntimeSchema<C> {
  return COMMAND_SCHEMAS[command]
}
