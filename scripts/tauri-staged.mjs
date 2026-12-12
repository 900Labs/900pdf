import { mkdtempSync, mkdirSync, rmSync } from 'node:fs'
import { spawnSync } from 'node:child_process'
import { dirname, join, relative, resolve, sep } from 'node:path'
import { resolveStageDirectory } from './stage-pdfium.mjs'
import { addStagingConfig, tauriBuildEnvironment } from './tauri-staged-args.mjs'
import { fileURLToPath } from 'node:url'

const root = resolve(dirname(fileURLToPath(import.meta.url)), '..')
let args = process.argv.slice(2)
const command = args[0]
const isBuild = ['build', 'bundle', 'dev'].includes(command)
let stage
let owned = false
try {
  if (isBuild) {
    const resourceRoot = join(root, 'src-tauri/resources')
    const provided = process.env.PDFIUM_STAGING_DIR
    if (provided) {
      stage = resolveStageDirectory(root, provided)
      mkdirSync(stage, { recursive: true })
    } else {
      const parent = join(resourceRoot, 'pdfium-instances')
      resolveStageDirectory(root, 'src-tauri/resources/pdfium-instances/preflight')
      mkdirSync(parent, { recursive: true })
      stage = mkdtempSync(join(parent, 'build-'))
      owned = true
    }
    const resourcePath = `resources/${relative(resourceRoot, stage).split(sep).join('/')}/`
    const override = {
      bundle: { resources: { 'resources/pdfium-bundle/': null, [resourcePath]: 'pdfium/' } },
    }
    args = addStagingConfig(args, override)
  }
  const cli = join(root, 'node_modules/@tauri-apps/cli/tauri.js')
  const result = spawnSync(process.execPath, [cli, ...args], {
    cwd: root,
    env: tauriBuildEnvironment({
      ...process.env,
      ...(stage ? { PDFIUM_STAGING_DIR: stage } : {}),
    }),
    stdio: 'inherit',
  })
  if (result.error) throw result.error
  process.exitCode = result.status ?? 1
} catch (error) {
  console.error(error.message)
  process.exitCode = 1
} finally {
  if (owned && stage) rmSync(stage, { recursive: true, force: true })
}
