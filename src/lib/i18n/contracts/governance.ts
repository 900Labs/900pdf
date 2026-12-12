import {
  APP_CONTRACT_VERSIONS,
  assertBoundaryContractVersion,
} from '$lib/contracts/governance/index.js'

export const I18N_CONTRACT_VERSION = APP_CONTRACT_VERSIONS.i18n

export function assertI18nContractVersion(version: number): void {
  assertBoundaryContractVersion('i18n', I18N_CONTRACT_VERSION, version)
}
