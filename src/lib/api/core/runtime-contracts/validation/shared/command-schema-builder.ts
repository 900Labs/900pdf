import type {
  ApiCommandArgs,
  ApiCommandManifest,
  ApiCommandName,
  ApiCommandResult,
  ApiDomainName,
} from '../../../../contracts/commands/index.js'
import type { CommandRuntimeSchema, RuntimeValidator } from '../../types.js'

export type DomainCommandName<D extends ApiDomainName> = ApiCommandManifest['domains'][D][number] &
  ApiCommandName

export type DomainCommandSchemas<D extends ApiDomainName> = {
  readonly [C in DomainCommandName<D>]: CommandRuntimeSchema<C>
}

export type CommandSchemaDomainManifest = {
  readonly [D in ApiDomainName]: DomainCommandSchemas<D>
}

export function schemaFor<C extends ApiCommandName>(
  args: RuntimeValidator<ApiCommandArgs<C>>,
  result: RuntimeValidator<ApiCommandResult<C>>
): CommandRuntimeSchema<C> {
  return { args, result }
}
