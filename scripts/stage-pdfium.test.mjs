import { test } from 'node:test'
import { createHash } from 'node:crypto'
import { spawnSync } from 'node:child_process'
import assert from 'node:assert/strict'
import {
  mkdtempSync,
  mkdirSync,
  readFileSync,
  readdirSync,
  rmSync,
  symlinkSync,
  writeFileSync,
} from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { hashNoticeTree, resolveStageDirectory, stagePdfium } from './stage-pdfium.mjs'
import { addStagingConfig } from './tauri-staged-args.mjs'

test('stages only the requested target and replaces stale files, failing closed', t => {
  const root = mkdtempSync(join(tmpdir(), '900pdf-stage-'))
  t.after(() => rmSync(root, { recursive: true, force: true }))
  const resources = join(root, 'sources')
  const destination = join(root, 'out')
  for (const [platform, os, lib] of [
    ['macos-aarch64', 'macos', 'libpdfium.dylib'],
    ['linux-arm64', 'linux', 'libpdfium.so'],
  ]) {
    mkdirSync(join(resources, platform), { recursive: true })
    mkdirSync(join(resources, 'notices', os, 'licenses'), { recursive: true })
    writeFileSync(join(resources, platform, lib), platform)
    writeFileSync(join(resources, 'notices', os, 'LICENSE'), os)
    writeFileSync(join(resources, 'notices', os, 'licenses', 'pdfium.txt'), os)
  }
  const digestOverrides = {
    'aarch64-apple-darwin': createHash('sha256').update('macos-aarch64').digest('hex'),
    'aarch64-unknown-linux-gnu': createHash('sha256').update('linux-arm64').digest('hex'),
  }
  const noticeDigestOverrides = {
    macos: hashNoticeTree(join(resources, 'notices', 'macos')),
    linux: hashNoticeTree(join(resources, 'notices', 'linux')),
  }
  mkdirSync(destination)
  writeFileSync(join(destination, 'stale.dll'), 'stale')
  stagePdfium({
    resources,
    destination,
    triple: 'aarch64-apple-darwin',
    digestOverrides,
    noticeDigestOverrides,
  })
  assert.deepEqual(readdirSync(destination).sort(), ['macos-aarch64', 'notices'])
  stagePdfium({
    resources,
    destination,
    triple: 'aarch64-unknown-linux-gnu',
    digestOverrides,
    noticeDigestOverrides,
  })
  assert.deepEqual(readdirSync(destination).sort(), ['linux-arm64', 'notices'])
  assert.deepEqual(readdirSync(join(destination, 'notices')), ['linux'])
  assert.equal(
    readFileSync(join(destination, 'linux-arm64', 'libpdfium.so'), 'utf8'),
    'linux-arm64'
  )
  writeFileSync(join(resources, 'notices', 'linux', 'LICENSE'), 'tampered')
  assert.throws(
    () =>
      stagePdfium({
        resources,
        destination,
        triple: 'aarch64-unknown-linux-gnu',
        digestOverrides,
        noticeDigestOverrides,
      }),
    /notice checksum mismatch/
  )
  assert.equal(exists(destination), false)
  writeFileSync(join(resources, 'notices', 'linux', 'LICENSE'), 'linux')
  writeFileSync(join(resources, 'linux-arm64', 'libpdfium.so'), 'wrong-architecture')
  assert.throws(
    () =>
      stagePdfium({
        resources,
        destination,
        triple: 'aarch64-unknown-linux-gnu',
        digestOverrides,
        noticeDigestOverrides,
      }),
    /checksum mismatch/
  )
  assert.equal(exists(destination), false)
  assert.throws(
    () => stagePdfium({ resources, destination, triple: 'x86_64-pc-windows-msvc' }),
    /Missing/
  )
  assert.equal(exists(destination), false)
  assert.throws(
    () => stagePdfium({ resources, destination, triple: 'universal-apple-darwin' }),
    /Unsupported/
  )
})

function exists(path) {
  try {
    readdirSync(path)
    return true
  } catch {
    return false
  }
}

test('adds target config before forwarded Cargo arguments', () => {
  assert.deepEqual(addStagingConfig(['build', '--target', 'a', '--', '--locked'], { marker: 1 }), [
    'build',
    '--target',
    'a',
    '--config',
    '{"marker":1}',
    '--',
    '--locked',
  ])
})

test('rejects unsafe stage paths', () => {
  const root = '/tmp/project'
  assert.throws(
    () => resolveStageDirectory(root, 'src-tauri/resources/pdfium'),
    /PDFIUM_STAGING_DIR/
  )
  assert.throws(
    () => resolveStageDirectory(root, 'src-tauri/resources/pdfium-instances/../pdfium'),
    /PDFIUM_STAGING_DIR/
  )
  assert.throws(() => resolveStageDirectory(root, '/tmp/elsewhere'), /PDFIUM_STAGING_DIR/)
})

test('CLI rejects a destructive outside path without touching its contents', t => {
  const outside = mkdtempSync(join(tmpdir(), '900pdf-stage-sentinel-'))
  t.after(() => rmSync(outside, { recursive: true, force: true }))
  writeFileSync(join(outside, 'sentinel'), 'keep')
  const result = spawnSync(process.execPath, ['scripts/stage-pdfium.mjs'], {
    env: {
      ...process.env,
      PDFIUM_STAGING_DIR: outside,
      TAURI_ENV_TARGET_TRIPLE: 'aarch64-apple-darwin',
    },
    encoding: 'utf8',
  })
  assert.notEqual(result.status, 0)
  assert.equal(readFileSync(join(outside, 'sentinel'), 'utf8'), 'keep')
})

test('rejects symlinked staging parents', t => {
  const root = mkdtempSync(join(tmpdir(), '900pdf-stage-symlink-'))
  t.after(() => rmSync(root, { recursive: true, force: true }))
  const resourceRoot = join(root, 'src-tauri', 'resources')
  mkdirSync(resourceRoot, { recursive: true })
  symlinkSync(
    tmpdir(),
    join(resourceRoot, 'pdfium-instances'),
    process.platform === 'win32' ? 'junction' : 'dir'
  )
  assert.throws(
    () => resolveStageDirectory(root, 'src-tauri/resources/pdfium-instances/build-1'),
    /symlinks/
  )
})
