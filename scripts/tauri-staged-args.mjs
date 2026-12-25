/** Keep Tauri's config flag before the separator that forwards arguments to Cargo. */
export function addStagingConfig(args, config) {
  const result = [...args]
  const separator = result.indexOf('--')
  result.splice(separator < 0 ? result.length : separator, 0, '--config', JSON.stringify(config))
  return result
}

// Production bundles include the native helper. Development and debug checks
// can use a locally installed engine without a separate C++ build.
export function ocrStageArgs(args) {
  const end = args.indexOf('--')
  const flags = args.slice(0, end < 0 ? args.length : end)
  if (!['build', 'bundle'].includes(flags[0]) || flags.includes('--debug')) return null
  const option = flags.findIndex(value => value === '--target' || value === '-t')
  const target =
    option >= 0 ? flags[option + 1] : flags.find(value => value.startsWith('--target='))?.slice(9)
  if (option >= 0 && !target) throw new Error('Missing target triple')
  return [
    '-B',
    'scripts/ocr/prepare.py',
    ...(flags[0] === 'bundle' ? ['--verify'] : []),
    ...(target ? ['--target', target] : []),
  ]
}

// On macOS, stripping can misalign LINKEDIT in both the host proc macros and the app.
// Keep release optimization, LTO and the installer size limit on every platform.
export function tauriBuildEnvironment(env, platform = process.platform) {
  return platform === 'darwin' ? { ...env, CARGO_PROFILE_RELEASE_STRIP: 'none' } : env
}
