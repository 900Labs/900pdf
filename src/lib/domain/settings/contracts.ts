import type { ZoomMode } from '$lib/domain/document/contracts.js'
import { isRegisteredLocaleCode, type RegisteredLocaleCode } from '$lib/i18n/contracts/locales.js'

export const SETTING_KEYS = {
  THEME: 'theme',
  LANGUAGE: 'language',
  DEFAULT_ZOOM_MODE: 'default_zoom_mode',
  DEFAULT_ZOOM_LEVEL: 'default_zoom_level',
  SIDEBAR_VISIBLE: 'sidebar_visible',
  SIDEBAR_WIDTH: 'sidebar_width',
  RECENT_FILES_MAX: 'recent_files_max',
  SCROLL_MODE: 'scroll_mode',
  SHOW_PAGE_NUMBERS: 'show_page_numbers',
  SMOOTH_SCROLL: 'smooth_scroll',
  HIGH_QUALITY_RENDER: 'high_quality_render',
} as const

export type SettingKey = (typeof SETTING_KEYS)[keyof typeof SETTING_KEYS]

export const SETTING_KEY_LIST = Object.freeze(Object.values(SETTING_KEYS) as readonly SettingKey[])

export function isSettingKey(value: unknown): value is SettingKey {
  return typeof value === 'string' && SETTING_KEY_LIST.includes(value as SettingKey)
}

export interface AppSettings {
  theme: 'light' | 'dark' | 'system'
  language: RegisteredLocaleCode
  defaultZoomMode: ZoomMode
  defaultZoomLevel: number
  sidebarVisible: boolean
  sidebarWidth: number
  recentFilesMax: number
  scrollMode: 'continuous' | 'single-page'
  showPageNumbers: boolean
  smoothScroll: boolean
  highQualityRender: boolean
}

export type AppSettingValueMap = {
  [SETTING_KEYS.THEME]: AppSettings['theme']
  [SETTING_KEYS.LANGUAGE]: AppSettings['language']
  [SETTING_KEYS.DEFAULT_ZOOM_MODE]: AppSettings['defaultZoomMode']
  [SETTING_KEYS.DEFAULT_ZOOM_LEVEL]: AppSettings['defaultZoomLevel']
  [SETTING_KEYS.SIDEBAR_VISIBLE]: AppSettings['sidebarVisible']
  [SETTING_KEYS.SIDEBAR_WIDTH]: AppSettings['sidebarWidth']
  [SETTING_KEYS.RECENT_FILES_MAX]: AppSettings['recentFilesMax']
  [SETTING_KEYS.SCROLL_MODE]: AppSettings['scrollMode']
  [SETTING_KEYS.SHOW_PAGE_NUMBERS]: AppSettings['showPageNumbers']
  [SETTING_KEYS.SMOOTH_SCROLL]: AppSettings['smoothScroll']
  [SETTING_KEYS.HIGH_QUALITY_RENDER]: AppSettings['highQualityRender']
}

export type AppSettingValue<K extends SettingKey> = AppSettingValueMap[K]

export const SETTING_STATE_PROPERTY_BY_KEY = {
  [SETTING_KEYS.THEME]: 'theme',
  [SETTING_KEYS.LANGUAGE]: 'language',
  [SETTING_KEYS.DEFAULT_ZOOM_MODE]: 'defaultZoomMode',
  [SETTING_KEYS.DEFAULT_ZOOM_LEVEL]: 'defaultZoomLevel',
  [SETTING_KEYS.SIDEBAR_VISIBLE]: 'sidebarVisible',
  [SETTING_KEYS.SIDEBAR_WIDTH]: 'sidebarWidth',
  [SETTING_KEYS.RECENT_FILES_MAX]: 'recentFilesMax',
  [SETTING_KEYS.SCROLL_MODE]: 'scrollMode',
  [SETTING_KEYS.SHOW_PAGE_NUMBERS]: 'showPageNumbers',
  [SETTING_KEYS.SMOOTH_SCROLL]: 'smoothScroll',
  [SETTING_KEYS.HIGH_QUALITY_RENDER]: 'highQualityRender',
} as const satisfies { readonly [K in SettingKey]: keyof AppSettings }

export type SettingStateProperty<K extends SettingKey> = (typeof SETTING_STATE_PROPERTY_BY_KEY)[K]

type SettingCodec<K extends SettingKey> = {
  parse: (rawValue: string) => AppSettingValue<K> | null
  serialize: (value: AppSettingValue<K>) => string
}

export type SettingDescriptor<K extends SettingKey> = SettingCodec<K> & {
  readonly key: K
  readonly property: SettingStateProperty<K>
  readonly defaultValue: AppSettingValue<K>
}

function defineSettingDescriptor<K extends SettingKey>(
  descriptor: SettingDescriptor<K>
): SettingDescriptor<K> {
  return Object.freeze(descriptor)
}

const THEMES: ReadonlySet<AppSettings['theme']> = new Set(['light', 'dark', 'system'])
const ZOOM_MODES: ReadonlySet<AppSettings['defaultZoomMode']> = new Set([
  'fit-width',
  'fit-page',
  'custom',
])
const SCROLL_MODES: ReadonlySet<AppSettings['scrollMode']> = new Set(['continuous', 'single-page'])

function isInRange(value: number, min: number, max: number): boolean {
  return value >= min && value <= max
}

function parseFiniteNumber(rawValue: string | undefined): number | null {
  if (rawValue == null) {
    return null
  }
  const parsed = Number(rawValue)
  return Number.isFinite(parsed) ? parsed : null
}

function parseStrictBoolean(rawValue: string): boolean | null {
  if (rawValue === 'true') {
    return true
  }
  if (rawValue === 'false') {
    return false
  }
  return null
}

export const SETTING_DESCRIPTORS = {
  [SETTING_KEYS.THEME]: defineSettingDescriptor({
    key: SETTING_KEYS.THEME,
    property: SETTING_STATE_PROPERTY_BY_KEY[SETTING_KEYS.THEME],
    defaultValue: 'system',
    parse: (rawValue: string): AppSettings['theme'] | null =>
      THEMES.has(rawValue as AppSettings['theme']) ? (rawValue as AppSettings['theme']) : null,
    serialize: (value: AppSettings['theme']) => value,
  }),
  [SETTING_KEYS.LANGUAGE]: defineSettingDescriptor({
    key: SETTING_KEYS.LANGUAGE,
    property: SETTING_STATE_PROPERTY_BY_KEY[SETTING_KEYS.LANGUAGE],
    defaultValue: 'en',
    parse: (rawValue: string): AppSettings['language'] | null =>
      isRegisteredLocaleCode(rawValue) ? rawValue : null,
    serialize: (value: AppSettings['language']) => value,
  }),
  [SETTING_KEYS.DEFAULT_ZOOM_MODE]: defineSettingDescriptor({
    key: SETTING_KEYS.DEFAULT_ZOOM_MODE,
    property: SETTING_STATE_PROPERTY_BY_KEY[SETTING_KEYS.DEFAULT_ZOOM_MODE],
    defaultValue: 'fit-width',
    parse: (rawValue: string): AppSettings['defaultZoomMode'] | null =>
      ZOOM_MODES.has(rawValue as AppSettings['defaultZoomMode'])
        ? (rawValue as AppSettings['defaultZoomMode'])
        : null,
    serialize: (value: AppSettings['defaultZoomMode']) => value,
  }),
  [SETTING_KEYS.DEFAULT_ZOOM_LEVEL]: defineSettingDescriptor({
    key: SETTING_KEYS.DEFAULT_ZOOM_LEVEL,
    property: SETTING_STATE_PROPERTY_BY_KEY[SETTING_KEYS.DEFAULT_ZOOM_LEVEL],
    defaultValue: 1.0,
    parse: (rawValue: string): AppSettings['defaultZoomLevel'] | null => {
      const parsed = parseFiniteNumber(rawValue)
      return parsed != null && isInRange(parsed, 0.1, 10) ? parsed : null
    },
    serialize: (value: AppSettings['defaultZoomLevel']) => String(value),
  }),
  [SETTING_KEYS.SIDEBAR_VISIBLE]: defineSettingDescriptor({
    key: SETTING_KEYS.SIDEBAR_VISIBLE,
    property: SETTING_STATE_PROPERTY_BY_KEY[SETTING_KEYS.SIDEBAR_VISIBLE],
    defaultValue: true,
    parse: (rawValue: string): AppSettings['sidebarVisible'] | null => parseStrictBoolean(rawValue),
    serialize: (value: AppSettings['sidebarVisible']) => String(value),
  }),
  [SETTING_KEYS.SIDEBAR_WIDTH]: defineSettingDescriptor({
    key: SETTING_KEYS.SIDEBAR_WIDTH,
    property: SETTING_STATE_PROPERTY_BY_KEY[SETTING_KEYS.SIDEBAR_WIDTH],
    defaultValue: 260,
    parse: (rawValue: string): AppSettings['sidebarWidth'] | null => {
      const parsed = parseFiniteNumber(rawValue)
      return parsed != null && Number.isInteger(parsed) && isInRange(parsed, 180, 480)
        ? parsed
        : null
    },
    serialize: (value: AppSettings['sidebarWidth']) => String(value),
  }),
  [SETTING_KEYS.RECENT_FILES_MAX]: defineSettingDescriptor({
    key: SETTING_KEYS.RECENT_FILES_MAX,
    property: SETTING_STATE_PROPERTY_BY_KEY[SETTING_KEYS.RECENT_FILES_MAX],
    defaultValue: 20,
    parse: (rawValue: string): AppSettings['recentFilesMax'] | null => {
      const parsed = parseFiniteNumber(rawValue)
      return parsed != null && Number.isInteger(parsed) && parsed >= 1 ? parsed : null
    },
    serialize: (value: AppSettings['recentFilesMax']) => String(value),
  }),
  [SETTING_KEYS.SCROLL_MODE]: defineSettingDescriptor({
    key: SETTING_KEYS.SCROLL_MODE,
    property: SETTING_STATE_PROPERTY_BY_KEY[SETTING_KEYS.SCROLL_MODE],
    defaultValue: 'continuous',
    parse: (rawValue: string): AppSettings['scrollMode'] | null =>
      SCROLL_MODES.has(rawValue as AppSettings['scrollMode'])
        ? (rawValue as AppSettings['scrollMode'])
        : null,
    serialize: (value: AppSettings['scrollMode']) => value,
  }),
  [SETTING_KEYS.SHOW_PAGE_NUMBERS]: defineSettingDescriptor({
    key: SETTING_KEYS.SHOW_PAGE_NUMBERS,
    property: SETTING_STATE_PROPERTY_BY_KEY[SETTING_KEYS.SHOW_PAGE_NUMBERS],
    defaultValue: true,
    parse: (rawValue: string): AppSettings['showPageNumbers'] | null =>
      parseStrictBoolean(rawValue),
    serialize: (value: AppSettings['showPageNumbers']) => String(value),
  }),
  [SETTING_KEYS.SMOOTH_SCROLL]: defineSettingDescriptor({
    key: SETTING_KEYS.SMOOTH_SCROLL,
    property: SETTING_STATE_PROPERTY_BY_KEY[SETTING_KEYS.SMOOTH_SCROLL],
    defaultValue: true,
    parse: (rawValue: string): AppSettings['smoothScroll'] | null => parseStrictBoolean(rawValue),
    serialize: (value: AppSettings['smoothScroll']) => String(value),
  }),
  [SETTING_KEYS.HIGH_QUALITY_RENDER]: defineSettingDescriptor({
    key: SETTING_KEYS.HIGH_QUALITY_RENDER,
    property: SETTING_STATE_PROPERTY_BY_KEY[SETTING_KEYS.HIGH_QUALITY_RENDER],
    defaultValue: false,
    parse: (rawValue: string): AppSettings['highQualityRender'] | null =>
      parseStrictBoolean(rawValue),
    serialize: (value: AppSettings['highQualityRender']) => String(value),
  }),
} as const satisfies { readonly [K in SettingKey]: SettingDescriptor<K> }

export const SETTING_DESCRIPTOR_LIST = Object.freeze(
  SETTING_KEY_LIST.map(key => SETTING_DESCRIPTORS[key])
) as readonly SettingDescriptor<SettingKey>[]

export const DEFAULT_SETTINGS = Object.freeze(
  Object.fromEntries(
    SETTING_DESCRIPTOR_LIST.map(descriptor => [descriptor.property, descriptor.defaultValue])
  )
) as unknown as AppSettings

function getSettingDescriptor<K extends SettingKey>(key: K): SettingDescriptor<K> {
  return SETTING_DESCRIPTORS[key] as unknown as SettingDescriptor<K>
}

export function parseSettingValue<K extends SettingKey>(
  key: K,
  rawValue: string | null | undefined
): AppSettingValueMap[K] | null {
  if (rawValue == null) {
    return null
  }
  return getSettingDescriptor(key).parse(rawValue)
}

export function serializeSettingValue<K extends SettingKey>(
  key: K,
  value: AppSettingValueMap[K]
): string {
  return getSettingDescriptor(key).serialize(value)
}

export function isSerializedSettingValue(key: SettingKey, rawValue: unknown): rawValue is string {
  return typeof rawValue === 'string' && parseSettingValue(key, rawValue) !== null
}

export type ParsedAppSettings = { [P in keyof AppSettings]: AppSettings[P] | null }

export function parseAppSettings(
  raw: Partial<Record<SettingKey, string | null | undefined>>
): ParsedAppSettings {
  const parsed = {} as ParsedAppSettings

  for (const descriptor of SETTING_DESCRIPTOR_LIST) {
    const key = descriptor.key
    parsed[descriptor.property] = parseSettingValue(key, raw[key]) as never
  }

  return parsed
}

function resolveOptionalSetting<T>(value: T | null, fallback: T): T {
  return value ?? fallback
}

export function resolveAppSettings(parsed: ParsedAppSettings): AppSettings {
  const resolved = {} as AppSettings

  for (const descriptor of SETTING_DESCRIPTOR_LIST) {
    const property = descriptor.property
    resolved[property] = resolveOptionalSetting(
      parsed[property],
      descriptor.defaultValue as AppSettings[typeof property]
    ) as never
  }

  return resolved
}
