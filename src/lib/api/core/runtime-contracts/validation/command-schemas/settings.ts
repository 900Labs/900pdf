import type { ApiCommandArgs, ApiCommandResult } from '../../../../contracts/commands/index.js'
import {
  isSerializedSettingValue,
  isSettingKey,
  type SettingKey,
} from '../../../../contracts/commands/settings.js'
import { hasStrictShape, isNumber, isObject, isString, isUndefined } from '../../guards.js'
import { schemaFor, type DomainCommandSchemas } from '../shared/command-schema-builder.js'

function isSettingsRecord(value: unknown): value is Partial<Record<SettingKey, string>> {
  if (!isObject(value)) {
    return false
  }

  return Object.entries(value).every(
    ([key, entryValue]) => isSettingKey(key) && isString(entryValue)
  )
}

export const SETTINGS_COMMAND_SCHEMAS = {
  get_api_contract_manifest: schemaFor<'get_api_contract_manifest'>(
    isUndefined,
    (value): value is ApiCommandResult<'get_api_contract_manifest'> =>
      hasStrictShape(value, {
        commandContractVersion: isNumber,
        pdfContractVersion: isNumber,
        runtimeProtocolVersion: isNumber,
      })
  ),
  get_all_settings: schemaFor<'get_all_settings'>(isUndefined, isSettingsRecord),
  save_setting: schemaFor<'save_setting'>((value): value is ApiCommandArgs<'save_setting'> => {
    if (!hasStrictShape(value, { key: isSettingKey, value: isString })) {
      return false
    }

    return isSerializedSettingValue(value.key as SettingKey, value.value)
  }, isUndefined),
  get_setting: schemaFor<'get_setting'>(
    (value): value is ApiCommandArgs<'get_setting'> => hasStrictShape(value, { key: isSettingKey }),
    (value): value is ApiCommandResult<'get_setting'> => value === null || isString(value)
  ),
  reset_settings: schemaFor<'reset_settings'>(isUndefined, isUndefined),
} as const satisfies DomainCommandSchemas<'settings'>
