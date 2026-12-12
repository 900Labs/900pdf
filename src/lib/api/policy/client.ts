import { createCommandHandler, type ApiCommandRunner } from '../protocol/client.js'
import type { AdminPolicyStatus, PluginRuntimeInspection } from '../contracts/commands/policy.js'

export interface PolicyApiClient {
  loadAdminPolicyStatus(): Promise<AdminPolicyStatus>
  inspectPluginRuntime(): Promise<PluginRuntimeInspection>
}

export function createPolicyApiClient(runner?: ApiCommandRunner): PolicyApiClient {
  const loadPolicy = createCommandHandler('get_admin_policy_status', () => undefined, runner)
  const inspectRuntime = createCommandHandler('inspect_plugin_runtime', () => undefined, runner)

  return {
    loadAdminPolicyStatus: loadPolicy,
    inspectPluginRuntime: inspectRuntime,
  }
}

const policyApiClient = createPolicyApiClient()

export const { inspectPluginRuntime, loadAdminPolicyStatus } = policyApiClient
