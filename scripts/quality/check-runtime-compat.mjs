#!/usr/bin/env node
import fs from 'node:fs'
import path from 'node:path'

const repoRoot = process.cwd()

function readText(relativePath) {
  const fullPath = path.join(repoRoot, relativePath)
  return fs.readFileSync(fullPath, 'utf8')
}

function fail(message) {
  console.error(`FAIL: ${message}`)
  process.exitCode = 1
}

function pass(message) {
  console.log(`PASS: ${message}`)
}

const targetRank = {
  ES2017: 1,
  ES2018: 2,
  ES2019: 3,
  ES2020: 4,
  ES2021: 5,
  ES2022: 6,
  ES2023: 7,
  ESNEXT: 99,
}

function checkTypeScriptTarget() {
  const tsconfig = JSON.parse(readText('tsconfig.json'))
  const targetRaw = String(tsconfig?.compilerOptions?.target ?? '').toUpperCase()
  if (!targetRaw) {
    fail('tsconfig.json must define compilerOptions.target.')
    return
  }

  const maxAllowed = 'ES2020'
  const targetValue = targetRank[targetRaw] ?? Number.POSITIVE_INFINITY
  const maxValue = targetRank[maxAllowed]
  if (targetValue > maxValue) {
    fail(`TypeScript target ${targetRaw} exceeds ${maxAllowed}.`)
    return
  }

  pass(`TypeScript target pinned to ${targetRaw} (<= ${maxAllowed}).`)
}

function checkViteBuildTarget() {
  const viteConfig = readText('vite.config.ts')
  const hasBuildTarget = /build\s*:\s*\{[\s\S]*target\s*:\s*['"]es2020['"]/i.test(viteConfig)
  if (!hasBuildTarget) {
    fail('vite.config.ts must set build.target to "es2020" for legacy runtime compatibility.')
    return
  }

  pass('Vite build target is explicitly pinned to es2020.')
}

function checkCargoRuntimeProfile() {
  const cargoToml = readText('src-tauri/Cargo.toml')

  if (!/rust-version\s*=\s*"[^"]+"/.test(cargoToml)) {
    fail('src-tauri/Cargo.toml must define rust-version.')
  } else {
    pass('Rust toolchain compatibility is pinned via rust-version.')
  }

  const profileRelease = cargoToml.match(/\[profile\.release\]([\s\S]*?)\n\[/m) ?? [
    null,
    cargoToml.split('[profile.release]')[1] ?? '',
  ]
  const profileBody = profileRelease[1] ?? ''

  if (!/panic\s*=\s*"abort"/.test(profileBody)) {
    fail('Release profile must keep panic = "abort" for smaller binaries.')
  } else {
    pass('Release profile keeps panic = "abort".')
  }

  if (!/lto\s*=\s*true/.test(profileBody)) {
    fail('Release profile must keep lto = true.')
  } else {
    pass('Release profile keeps lto = true.')
  }

  if (!/strip\s*=\s*true/.test(profileBody)) {
    fail('Release profile must keep strip = true.')
  } else {
    pass('Release profile keeps strip = true.')
  }

  const optMatch = profileBody.match(/opt-level\s*=\s*"([^"]+)"/)
  const optLevel = optMatch?.[1]
  if (optLevel !== 's' && optLevel !== 'z') {
    fail('Release profile must use opt-level = "s" or "z".')
  } else {
    pass(`Release profile uses size-optimized opt-level = "${optLevel}".`)
  }
}

function checkNodeEngine() {
  const packageJson = JSON.parse(readText('package.json'))
  const nodeRange = packageJson?.engines?.node
  const expectedNodeRange = '^22.17.0 || ^24.0.0'
  if (!nodeRange) {
    fail('package.json must define engines.node.')
    return
  }

  if (nodeRange.trim() !== expectedNodeRange) {
    fail(`engines.node should remain "${expectedNodeRange}" (found: ${nodeRange}).`)
    return
  }

  pass(`Node engine policy pinned to ${nodeRange}.`)
}

console.log('Running runtime compatibility guardrails...')
checkTypeScriptTarget()
checkViteBuildTarget()
checkCargoRuntimeProfile()
checkNodeEngine()

if (process.exitCode && process.exitCode !== 0) {
  console.error('\nRuntime compatibility guardrails failed.')
  process.exit(process.exitCode)
}

console.log('\nRuntime compatibility guardrails passed.')
