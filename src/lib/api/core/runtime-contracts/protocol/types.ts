import type {
  ApiCommandArgs,
  ApiCommandName,
  ApiCommandResult,
} from '../../../contracts/commands/index.js'
import { API_RUNTIME_PROTOCOL_VERSION } from '../../../../contracts/governance/api.js'
import type { ApiCompatibilityManifest } from '../../../../contracts/governance/api.js'

export const IPC_CONTRACT_VERSION = API_RUNTIME_PROTOCOL_VERSION

type IpcContractVersion = typeof IPC_CONTRACT_VERSION

export interface ApiRequestEnvelope<C extends ApiCommandName = ApiCommandName> {
  readonly version: IpcContractVersion
  readonly manifest: ApiCompatibilityManifest
  readonly command: C
  readonly args: ApiCommandArgs<C>
}

export interface ApiResponseEnvelope<C extends ApiCommandName = ApiCommandName> {
  readonly version: IpcContractVersion
  readonly command: C
  readonly result: ApiCommandResult<C>
}
