import { createHash } from 'node:crypto'
import {
  cpSync,
  existsSync,
  lstatSync,
  mkdirSync,
  readFileSync,
  readdirSync,
  rmSync,
  statSync,
} from 'node:fs'
import { dirname, isAbsolute, join, relative, resolve, sep } from 'node:path'
import { fileURLToPath } from 'node:url'

const targets = {
  'aarch64-apple-darwin': [
    'macos-aarch64',
    'macos',
    'libpdfium.dylib',
    '858f0676a1ac5b666673fc6e56b4401f95907a3fc66fa4635d626097a04c205b',
  ],
  'x86_64-apple-darwin': [
    'macos-x86_64',
    'macos',
    'libpdfium.dylib',
    'c4ae7ca1583e04449d07f1985ce258a3f935583279fd46fa89f528106301b929',
  ],
  'x86_64-pc-windows-msvc': [
    'windows-x86_64',
    'windows',
    'pdfium.dll',
    '6b963c2be9cacbaa0c0c7f4bf6d20d2fd16729ebdaa9989978b0f7b119c1c1cb',
  ],
  'x86_64-unknown-linux-gnu': [
    'linux-x86_64',
    'linux',
    'libpdfium.so',
    '2383a414050dd21ae5300b119ad8a72360ef92cff820b4c685c047dc272c2794',
  ],
  'aarch64-unknown-linux-gnu': [
    'linux-arm64',
    'linux',
    'libpdfium.so',
    'deab139b06cba02552d0d695eb4789600da41a2df9d9176f3ec5ce477bff53a8',
  ],
}

const noticeDigests = {
  linux: 'b04b0a16b549d0ceae4fb1b7fa45ab04cf17a8410b7f1d7174801258799a4492',
  macos: 'f190366efed396c79e37b4e906658b807d29dbfd50d0ed7cc82aea5379eb0ca9',
  windows: 'd1a1dff2523a61abf7220b53fb582e02fd0a9cd5eca01a8250c5a142ad544a35',
}

export function hashNoticeTree(root) {
  const hash = createHash('sha256')
  function visit(path, prefix = '') {
    const entries = readdirSync(path, { withFileTypes: true }).sort((a, b) =>
      a.name < b.name ? -1 : a.name > b.name ? 1 : 0
    )
    for (const entry of entries) {
      const name = prefix ? `${prefix}/${entry.name}` : entry.name
      const file = join(path, entry.name)
      if (entry.isDirectory()) visit(file, name)
      else if (entry.isFile()) {
        hash.update(`${name}\0`)
        hash.update(readFileSync(file))
      } else throw new Error(`Unsupported PDFium notice entry: ${file}`)
    }
  }
  visit(root)
  return hash.digest('hex')
}

export function resolveStageDirectory(root, requested) {
  const resourceRoot = join(root, 'src-tauri/resources')
  const stage = resolve(root, requested || 'src-tauri/resources/pdfium-bundle')
  const inside = relative(resourceRoot, stage)
  const allowed = inside === 'pdfium-bundle' || inside.startsWith(`pdfium-instances${sep}`)
  if (!allowed || isAbsolute(inside) || inside.split(sep).includes('..')) {
    throw new Error(
      'PDFIUM_STAGING_DIR must be pdfium-bundle or a dedicated pdfium-instances directory'
    )
  }
  // Never follow a symlinked staging parent into an unrelated directory.
  const components = [resourceRoot]
  let current = resourceRoot
  for (const component of inside.split(sep)) {
    current = join(current, component)
    components.push(current)
  }
  for (const path of components) {
    try {
      if (lstatSync(path).isSymbolicLink())
        throw new Error('PDFium staging paths cannot contain symlinks')
    } catch (error) {
      if (error.code !== 'ENOENT') throw error
    }
  }
  return stage
}

function requireCompatibleMacOS(binary, triple) {
  // The pinned macOS libraries are thin, little-endian 64-bit Mach-O dylibs.
  const cpuType = triple === 'aarch64-apple-darwin' ? 0x0100000c : 0x01000007
  const headerSize = 32
  if (
    binary.length < headerSize ||
    binary.readUInt32LE(0) !== 0xfeedfacf ||
    binary.readUInt32LE(4) !== cpuType ||
    binary.readUInt32LE(12) !== 6 // MH_DYLIB
  ) {
    throw new Error(`Invalid macOS PDFium dylib for ${triple}`)
  }

  const commandCount = binary.readUInt32LE(16)
  const commandsEnd = headerSize + binary.readUInt32LE(20)
  const invalidCommands = `Invalid Mach-O load commands in macOS PDFium for ${triple}`
  if (commandsEnd > binary.length) throw new Error(invalidCommands)

  let offset = headerSize
  let minimum = 0
  for (let index = 0; index < commandCount; index++) {
    if (offset + 8 > commandsEnd) throw new Error(invalidCommands)
    const type = binary.readUInt32LE(offset)
    const size = binary.readUInt32LE(offset + 4)
    if (size < 8 || size % 8 !== 0 || offset + size > commandsEnd) {
      throw new Error(invalidCommands)
    }
    if (type === 0x32) {
      // LC_BUILD_VERSION
      if (size < 24 || binary.readUInt32LE(offset + 8) !== 1 || minimum) {
        throw new Error(invalidCommands)
      }
      minimum = binary.readUInt32LE(offset + 12)
    } else if (type === 0x24) {
      // LC_VERSION_MIN_MACOSX
      if (size !== 16 || minimum) throw new Error(invalidCommands)
      minimum = binary.readUInt32LE(offset + 8)
    }
    offset += size
  }
  if (offset !== commandsEnd) throw new Error(invalidCommands)
  if (!minimum) throw new Error(`Missing minimum macOS version in PDFium for ${triple}`)

  const config = JSON.parse(
    readFileSync(new URL('../src-tauri/tauri.conf.json', import.meta.url), 'utf8')
  )
  const declared = config.bundle?.macOS?.minimumSystemVersion
  if (typeof declared !== 'string' || !/^\d+(\.\d+){0,2}$/.test(declared)) {
    throw new Error(
      'Declare a valid bundle.macOS.minimumSystemVersion in src-tauri/tauri.conf.json'
    )
  }
  const [major, minor = 0, patch = 0] = declared.split('.').map(Number)
  if (major < 1 || major > 0xffff || minor > 0xff || patch > 0xff) {
    throw new Error(
      'Declare a valid bundle.macOS.minimumSystemVersion in src-tauri/tauri.conf.json'
    )
  }
  if (minimum > major * 65536 + minor * 256 + patch) {
    const required = [minimum >>> 16, (minimum >>> 8) & 0xff, minimum & 0xff].join('.')
    throw new Error(
      `PDFium for ${triple} requires macOS ${required}, above the app minimum ${declared}`
    )
  }
}

export function stagePdfium({
  resources,
  destination,
  triple,
  digestOverrides = {},
  noticeDigestOverrides = {},
}) {
  // Clear a prior target even on failure, so an unsuccessful stage cannot leave
  // a bundle looking valid with resources from a previous build.
  rmSync(destination, { recursive: true, force: true })
  const target = targets[triple]
  if (!target) throw new Error(`Unsupported PDFium target triple: ${triple || '(missing)'}`)
  const [platform, notices, library, pinnedDigest] = target
  const sourceLibrary = join(resources, platform, library)
  const sourceNotices = join(resources, 'notices', notices)
  if (!existsSync(sourceLibrary) || !statSync(sourceLibrary).isFile()) {
    throw new Error(`Missing ${sourceLibrary}; run npm run pdfium:install for ${platform}`)
  }
  const libraryBytes = readFileSync(sourceLibrary)
  const actualDigest = createHash('sha256').update(libraryBytes).digest('hex')
  if (actualDigest !== (digestOverrides[triple] ?? pinnedDigest)) {
    throw new Error(
      `PDFium library checksum mismatch for ${platform}; rerun npm run pdfium:install`
    )
  }
  if (notices === 'macos') requireCompatibleMacOS(libraryBytes, triple)
  if (!existsSync(join(sourceNotices, 'LICENSE')) || !existsSync(join(sourceNotices, 'licenses'))) {
    throw new Error(`Missing PDFium notices in ${sourceNotices}`)
  }
  if (
    hashNoticeTree(sourceNotices) !== (noticeDigestOverrides[notices] ?? noticeDigests[notices])
  ) {
    throw new Error(`PDFium notice checksum mismatch for ${notices}`)
  }
  mkdirSync(join(destination, platform), { recursive: true })
  cpSync(sourceLibrary, join(destination, platform, library))
  mkdirSync(join(destination, 'notices'), { recursive: true })
  cpSync(sourceNotices, join(destination, 'notices', notices), { recursive: true })
  return platform
}

if (process.argv[1] && resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  const root = resolve(dirname(fileURLToPath(import.meta.url)), '..')
  try {
    const platform = stagePdfium({
      resources: join(root, 'src-tauri/resources/pdfium'),
      destination: resolveStageDirectory(root, process.env.PDFIUM_STAGING_DIR),
      triple: process.env.TAURI_ENV_TARGET_TRIPLE,
    })
    console.log(`Staged PDFium and notices for ${platform}`)
  } catch (error) {
    console.error(error.message)
    process.exitCode = 1
  }
}
