import { core } from '@tauri-apps/api'
import type { ApiCommandArgs, ApiCommandName } from '../contracts/commands/index.js'

export interface ApiTransport {
  invoke<C extends ApiCommandName>(command: C, payload: ApiCommandArgs<C>): Promise<unknown>
}

export const tauriApiTransport: ApiTransport = {
  invoke: (command, payload) => core.invoke(command, payload),
}
