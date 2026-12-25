#!/usr/bin/env node
import { spawnSync } from 'node:child_process'
import fs from 'node:fs'
import path from 'node:path'

const repoRoot = process.cwd()

const MAX_DIRECT_RUNTIME_DEPS = 6
const MAX_OPTIONAL_DEPS = 8
const MAX_DIRECT_RUST_RUNTIME_DEPS = 19
const BANNED_RUNTIME_DEPS = [
  'react',
  'react-dom',
  'next',
  'vue',
  '@angular/core',
  'lodash',
  'moment',
  'three',
  'chart.js',
]
const BANNED_RUST_RUNTIME_DEPS = [
  'curl',
  'hyper',
  'isahc',
  'native-tls',
  'openssl',
  'reqwest',
  'surf',
  'ureq',
  'webbrowser',
]
const ALLOWED_RUST_RUNTIME_DEPS = new Map([
  ['chrono', 'annotation and recent-file timestamps'],
  ['env_logger', 'desktop log initialization'],
  ['getrandom', 'operating system randomness for protected PDF copies'],
  ['image', 'PNG, JPEG and TIFF page export encoding'],
  ['log', 'shared Rust logging facade'],
  ['lopdf', 'PDF structure edits and encrypted copies'],
  ['pdfium-render', 'PDFium binding for open, render, search, and export workflows'],
  ['regex', 'bounded redaction target search for emails, phone-like text, and custom patterns'],
  ['rusqlite', 'local SQLite storage for annotations, bookmarks, settings, and recent files'],
  ['rustybuzz', 'local TrueType glyph shaping for Unicode PDF text boxes'],
  ['same-file', 'protect open PDFs and input files when an output path is an alias'],
  ['serde', 'typed Tauri IPC and persistence serialization'],
  ['serde_json', 'JSON IPC, manifests, and annotation import/export'],
  ['sha2', 'content-derived document identity hashing'],
  ['tauri', 'desktop shell, IPC, app lifecycle, and resource handling'],
  ['tauri-plugin-dialog', 'OS file picker and save dialogs'],
  ['unicode-script', 'identify supported writing systems before shaping a text box'],
  ['uuid', 'document, annotation, and bookmark identifiers'],
  ['zip', 'write locally generated DOCX parts without additional codecs'],
])
const TOOLCHAIN_OWNED_OPTIONAL_DEP_PATTERNS = [/^@rollup\/rollup-/]
const CARGO_MANIFEST_PATH = path.join(repoRoot, 'src-tauri', 'Cargo.toml')

function readPackageJson() {
  const content = fs.readFileSync(path.join(repoRoot, 'package.json'), 'utf8')
  return JSON.parse(content)
}

function fail(message) {
  console.error(`FAIL: ${message}`)
  process.exitCode = 1
}

function pass(message) {
  console.log(`PASS: ${message}`)
}

function readCargoMetadata() {
  const result = spawnSync(
    'cargo',
    ['metadata', '--format-version', '1', '--no-deps', '--manifest-path', CARGO_MANIFEST_PATH],
    {
      cwd: repoRoot,
      encoding: 'utf8',
      stdio: ['ignore', 'pipe', 'pipe'],
    }
  )

  if (result.error) {
    fail(`Unable to run cargo metadata for Rust dependency budget: ${result.error.message}.`)
    return null
  }

  if (result.status !== 0) {
    fail(
      `cargo metadata failed for Rust dependency budget: ${result.stderr.trim() || result.stdout.trim()}.`
    )
    return null
  }

  try {
    return JSON.parse(result.stdout)
  } catch (error) {
    fail(`cargo metadata returned invalid JSON: ${error.message}.`)
    return null
  }
}

function checkRustDependencyBudget() {
  const metadata = readCargoMetadata()
  if (!metadata) {
    return
  }

  const rootPackage =
    metadata.packages?.find(pkg => pkg.id === metadata.workspace_members?.[0]) ??
    metadata.packages?.find(pkg => pkg.manifest_path === CARGO_MANIFEST_PATH)

  if (!rootPackage) {
    fail('Unable to find the root Rust package in cargo metadata output.')
    return
  }

  const rustRuntimeDeps = rootPackage.dependencies
    .filter(dep => dep.kind === null && dep.target === null)
    .map(dep => dep.rename ?? dep.name)
    .sort()
  const allowedRustDeps = [...ALLOWED_RUST_RUNTIME_DEPS.keys()].sort()

  if (rustRuntimeDeps.length > MAX_DIRECT_RUST_RUNTIME_DEPS) {
    fail(
      `Rust runtime dependency budget exceeded: ${rustRuntimeDeps.length}/${MAX_DIRECT_RUST_RUNTIME_DEPS}. ` +
        `Direct runtime dependencies: ${rustRuntimeDeps.join(', ')}.`
    )
  } else {
    pass(
      `Rust runtime dependency budget OK: ${rustRuntimeDeps.length}/${MAX_DIRECT_RUST_RUNTIME_DEPS}.`
    )
  }

  const unexpectedRustDeps = rustRuntimeDeps.filter(dep => !ALLOWED_RUST_RUNTIME_DEPS.has(dep))
  const missingRustDeps = allowedRustDeps.filter(dep => !rustRuntimeDeps.includes(dep))
  if (unexpectedRustDeps.length > 0 || missingRustDeps.length > 0) {
    if (unexpectedRustDeps.length > 0) {
      fail(`Unexpected Rust runtime dependencies detected: ${unexpectedRustDeps.join(', ')}.`)
    }
    if (missingRustDeps.length > 0) {
      fail(`Expected Rust runtime dependencies are missing: ${missingRustDeps.join(', ')}.`)
    }
  } else {
    pass(`Rust runtime dependency allowlist OK: ${allowedRustDeps.length} approved crates.`)
  }

  const bannedRustFound = rustRuntimeDeps.filter(dep => BANNED_RUST_RUNTIME_DEPS.includes(dep))
  if (bannedRustFound.length > 0) {
    fail(`Banned Rust runtime dependencies detected: ${bannedRustFound.join(', ')}.`)
  } else {
    pass('No banned Rust runtime dependencies detected.')
  }
}

console.log('Running dependency-budget guardrails...')

const packageJson = readPackageJson()
const runtimeDeps = Object.keys(packageJson.dependencies ?? {})
const optionalDeps = Object.keys(packageJson.optionalDependencies ?? {})

if (runtimeDeps.length > MAX_DIRECT_RUNTIME_DEPS) {
  fail(
    `Runtime dependency budget exceeded: ${runtimeDeps.length}/${MAX_DIRECT_RUNTIME_DEPS}. ` +
      `Trim dependencies or justify policy update in PERFORMANCE_BUDGET.md.`
  )
} else {
  pass(`Runtime dependency budget OK: ${runtimeDeps.length}/${MAX_DIRECT_RUNTIME_DEPS}.`)
}

if (optionalDeps.length > MAX_OPTIONAL_DEPS) {
  fail(`Optional dependency budget exceeded: ${optionalDeps.length}/${MAX_OPTIONAL_DEPS}.`)
} else {
  pass(`Optional dependency budget OK: ${optionalDeps.length}/${MAX_OPTIONAL_DEPS}.`)
}

const bannedFound = runtimeDeps.filter(dep => BANNED_RUNTIME_DEPS.includes(dep))
if (bannedFound.length > 0) {
  fail(`Banned runtime dependencies detected: ${bannedFound.join(', ')}.`)
} else {
  pass('No banned runtime dependencies detected.')
}

const toolchainOwnedOptionalPins = optionalDeps.filter(dep =>
  TOOLCHAIN_OWNED_OPTIONAL_DEP_PATTERNS.some(pattern => pattern.test(dep))
)
if (toolchainOwnedOptionalPins.length > 0) {
  fail(
    `Toolchain-owned optional dependencies must stay transitive: ${toolchainOwnedOptionalPins.join(', ')}.`
  )
} else {
  pass('No toolchain-owned optional dependencies are pinned directly.')
}

checkRustDependencyBudget()

if (process.exitCode && process.exitCode !== 0) {
  console.error('\nDependency-budget guardrails failed.')
  process.exit(process.exitCode)
}

console.log('\nDependency-budget guardrails passed.')
