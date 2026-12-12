export interface ShortcutRegistration {
  label: string
  key: string
  ctrl?: boolean
  shift?: boolean
  alt?: boolean
  handler: () => void | Promise<void>
}
