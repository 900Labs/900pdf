import type {
  ApiCommandArgs,
  ApiCommandName,
  ApiCommandResult,
} from '../contracts/commands/index.js'
import { invokeApiCommand, type ArgsTuple } from './invoke.js'

export type ApiCommandRunner = <C extends ApiCommandName>(
  command: C,
  args: ApiCommandArgs<C>
) => Promise<ApiCommandResult<C>>

export type ApiCommandHandler<C extends ApiCommandName, Params extends readonly unknown[]> = (
  ...params: Params
) => Promise<ApiCommandResult<C>>

export const defaultApiCommandRunner: ApiCommandRunner = (command, args) => {
  const commandArgs = args === undefined ? [] : [args]
  return invokeApiCommand(command, ...(commandArgs as ArgsTuple<typeof command>))
}

export function createCommandHandler<C extends ApiCommandName, Params extends readonly unknown[]>(
  command: C,
  buildArgs: (...params: Params) => ApiCommandArgs<C>,
  runner: ApiCommandRunner = defaultApiCommandRunner
): ApiCommandHandler<C, Params> {
  return (...params: Params) => runner(command, buildArgs(...params))
}
