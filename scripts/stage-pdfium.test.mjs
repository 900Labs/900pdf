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
import { addStagingConfig, ocrStageArgs, tauriBuildEnvironment } from './tauri-staged-args.mjs'

test('keeps Mac release tools and binaries loadable without changing other hosts', () => {
  const parent = { PDFIUM_STAGING_DIR: 'test-stage' }
  assert.deepEqual(tauriBuildEnvironment(parent, 'darwin'), {
    ...parent,
    CARGO_PROFILE_RELEASE_STRIP: 'none',
  })
  assert.deepEqual(tauriBuildEnvironment(parent, 'linux'), parent)
  assert.deepEqual(tauriBuildEnvironment(parent, 'win32'), parent)
  assert.equal(parent.CARGO_PROFILE_RELEASE_STRIP, undefined)
})

test('builds OCR once, checks it before bundling, and ignores flags forwarded to Cargo', () => {
  const base = ['-B', 'scripts/ocr/prepare.py']
  const target = 'x86_64-pc-windows-msvc'
  assert.deepEqual(ocrStageArgs(['build', '--no-bundle', '--', '--debug']), base)
  assert.deepEqual(ocrStageArgs(['build', '--target', target]), [...base, '--target', target])
  assert.deepEqual(ocrStageArgs(['bundle', '--target=' + target]), [
    ...base,
    '--verify',
    '--target',
    target,
  ])
  assert.equal(ocrStageArgs(['bundle', '--debug']), null)
  assert.equal(ocrStageArgs(['dev']), null)
  assert.throws(() => ocrStageArgs(['build', '-t']), /Missing target/)
})

const macTargets = [
  ['aarch64-apple-darwin', 'macos-aarch64', 0x0100000c],
  ['x86_64-apple-darwin', 'macos-x86_64', 0x01000007],
]

function macPdfium(cpuType, { version = 12 << 16, platform = 1, command = 0x32 } = {}) {
  const header = Buffer.alloc(32)
  header.writeUInt32LE(0xfeedfacf, 0)
  header.writeUInt32LE(cpuType, 4)
  header.writeUInt32LE(6, 12) // MH_DYLIB
  const loadCommand = Buffer.alloc(command === 0x24 ? 16 : 24)
  loadCommand.writeUInt32LE(command, 0)
  loadCommand.writeUInt32LE(loadCommand.length, 4)
  if (command === 0x24) {
    loadCommand.writeUInt32LE(version, 8)
  } else {
    loadCommand.writeUInt32LE(platform, 8)
    loadCommand.writeUInt32LE(version, 12)
  }
  header.writeUInt32LE(1, 16)
  header.writeUInt32LE(loadCommand.length, 20)
  return Buffer.concat([header, loadCommand])
}

test('stages only the requested target and replaces stale files, failing closed', t => {
  const root = mkdtempSync(join(tmpdir(), '900pdf-stage-'))
  t.after(() => rmSync(root, { recursive: true, force: true }))
  const resources = join(root, 'sources')
  const destination = join(root, 'out')
  const arm64Dylib = macPdfium(macTargets[0][2])
  for (const [platform, os, lib, contents] of [
    ['macos-aarch64', 'macos', 'libpdfium.dylib', arm64Dylib],
    ['linux-arm64', 'linux', 'libpdfium.so', 'linux-arm64'],
  ]) {
    mkdirSync(join(resources, platform), { recursive: true })
    mkdirSync(join(resources, 'notices', os, 'licenses'), { recursive: true })
    writeFileSync(join(resources, platform, lib), contents)
    writeFileSync(join(resources, 'notices', os, 'LICENSE'), os)
    writeFileSync(join(resources, 'notices', os, 'licenses', 'pdfium.txt'), os)
  }
  const digestOverrides = {
    'aarch64-apple-darwin': createHash('sha256').update(arm64Dylib).digest('hex'),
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

for (const [triple, platform, cpuType] of macTargets) {
  test(`checks the declared macOS floor for ${triple} during staging`, t => {
    const root = mkdtempSync(join(tmpdir(), '900pdf-stage-macos-'))
    t.after(() => rmSync(root, { recursive: true, force: true }))
    const resources = join(root, 'sources')
    const destination = join(root, 'out')
    const sourceNotices = join(resources, 'notices', 'macos')
    mkdirSync(join(sourceNotices, 'licenses'), { recursive: true })
    writeFileSync(join(sourceNotices, 'LICENSE'), 'macos')
    mkdirSync(join(resources, platform), { recursive: true })
    const dylib = join(resources, platform, 'libpdfium.dylib')

    function stage(binary) {
      writeFileSync(dylib, binary)
      return stagePdfium({
        resources,
        destination,
        triple,
        digestOverrides: { [triple]: createHash('sha256').update(binary).digest('hex') },
        noticeDigestOverrides: { macos: hashNoticeTree(sourceNotices) },
      })
    }

    assert.equal(stage(macPdfium(cpuType)), platform)
    assert.throws(
      () => stage(macPdfium(cpuType, { version: (12 << 16) + 1 })),
      /requires macOS 12\.0\.1, above the app minimum 12\.0/
    )
    assert.equal(exists(destination), false)

    assert.equal(stage(macPdfium(cpuType, { command: 0x24 })), platform)
    assert.throws(() => stage(macPdfium(cpuType, { platform: 2 })), /Invalid Mach-O load commands/)
    assert.equal(exists(destination), false)
    assert.throws(() => stage(macPdfium(cpuType, { command: 0 })), /Missing minimum macOS version/)
    assert.throws(() => stage(macPdfium(cpuType).subarray(0, -1)), /Invalid Mach-O load commands/)
    assert.throws(() => stage(macPdfium(0)), /Invalid macOS PDFium dylib/)
  })
}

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
