import { toApiError } from '../core/errors.js'
import type {
  ApiCommandArgs,
  ApiCommandName,
  ApiCommandResult,
} from '../contracts/commands/index.js'
import { assertApiCompatibilityContract } from './handshake.js'
import { tauriApiTransport, type ApiTransport } from './transport.js'
import {
  assertRequestContract,
  assertResponseContract,
  createRequestEnvelope,
  createResponseEnvelope,
} from '../core/runtime-contracts/protocol/envelope.js'

export type ArgsTuple<C extends ApiCommandName> =
  ApiCommandArgs<C> extends undefined ? [] : [args: ApiCommandArgs<C>]

export interface InvokePipeline {
  readonly assertCompatibilityContract?: () => Promise<void>
  readonly transport?: ApiTransport
}

export function executeApiCommand<C extends ApiCommandName>(
  command: C,
  payload: ApiCommandArgs<C>,
  pipeline: InvokePipeline = {}
): Promise<ApiCommandResult<C>> {
  const assertCompatibilityContract =
    pipeline.assertCompatibilityContract ?? assertApiCompatibilityContract
  const transport = pipeline.transport ?? tauriApiTransport

  return Promise.resolve()
    .then(() => {
      assertRequestContract(createRequestEnvelope(command, payload))
      return assertCompatibilityContract()
    })
    .then(() => transport.invoke(command, payload))
    .then(rawResult => {
      const responseEnvelope = createResponseEnvelope(command, rawResult)
      assertResponseContract(responseEnvelope)
      return responseEnvelope.result
    })
}

export async function invokeApiCommand<C extends ApiCommandName>(
  command: C,
  ...args: ArgsTuple<C>
): Promise<ApiCommandResult<C>> {
  try {
    const payload = (args[0] ?? undefined) as ApiCommandArgs<C>
    return await executeApiCommand(command, payload)
  } catch (error: unknown) {
    throw toApiError(error)
  }
}
