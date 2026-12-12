import type {
  ApiCommandArgs,
  ApiCommandName,
  ApiCommandResult,
} from '../../contracts/commands/index.js'

export {
  IPC_CONTRACT_VERSION,
  type ApiRequestEnvelope,
  type ApiResponseEnvelope,
} from './protocol/types.js'

export type RuntimeValidator<T = unknown> = (value: unknown) => value is T

export type CommandRuntimeSchema<C extends ApiCommandName = ApiCommandName> = {
  readonly args: RuntimeValidator<ApiCommandArgs<C>>
  readonly result: RuntimeValidator<ApiCommandResult<C>>
}

export type CommandRuntimeSchemas = {
  readonly [C in ApiCommandName]: CommandRuntimeSchema<C>
}
