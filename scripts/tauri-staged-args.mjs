/** Keep Tauri's config flag before the separator that forwards arguments to Cargo. */
export function addStagingConfig(args, config) {
  const result = [...args]
  const separator = result.indexOf('--')
  result.splice(separator < 0 ? result.length : separator, 0, '--config', JSON.stringify(config))
  return result
}
