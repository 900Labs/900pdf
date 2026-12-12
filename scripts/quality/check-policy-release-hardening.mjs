#!/usr/bin/env node
import fs from 'node:fs'
import path from 'node:path'

const repoRoot = process.cwd()

function readText(relativePath) {
  return fs.readFileSync(path.join(repoRoot, relativePath), 'utf8')
}

function readJson(relativePath) {
  return JSON.parse(readText(relativePath))
}

function fail(message) {
  console.error(`FAIL: ${message}`)
  process.exitCode = 1
}

function pass(message) {
  console.log(`PASS: ${message}`)
}

function requireText(label, relativePath, text) {
  const source = readText(relativePath)
  if (!source.includes(text)) {
    fail(`${label} missing from ${relativePath}.`)
    return
  }

  pass(label)
}

console.log('Running policy and release-hardening guardrails...')

const samplePolicy = readJson('docs/admin-policy.example.json')

if (samplePolicy.networkDisabled !== true) {
  fail('Admin policy example must keep networkDisabled=true.')
} else {
  pass('Admin policy example keeps network disabled.')
}

if (samplePolicy.updatePolicy?.automaticChecks !== false) {
  fail('Admin policy example must keep automatic update checks disabled.')
} else {
  pass('Admin policy example keeps automatic update checks disabled.')
}

if (samplePolicy.pluginPolicy?.allowedCapabilities?.includes('network')) {
  fail('Admin policy example must not define a network plugin capability.')
} else {
  pass('Admin policy example avoids network plugin capabilities.')
}

requireText(
  'Admin policy docs describe local policy path',
  'docs/ADMIN_POLICY.md',
  'admin-policy.json'
)
requireText(
  'Admin policy docs state plugin JavaScript is not executed',
  'docs/ADMIN_POLICY.md',
  'never executes plugin JavaScript'
)
requireText(
  'Plugin guide states current builds do not load plugin JavaScript',
  'plugins/README.md',
  'Current Sprint 12 builds do not load plugin JavaScript'
)
requireText('README links admin policy docs', 'README.md', './docs/ADMIN_POLICY.md')
requireText(
  'Compatibility matrix names 900PDF release targets',
  'COMPATIBILITY_MATRIX.md',
  '900PDF Release Targets'
)
requireText(
  'Release workflow runs policy hardening guardrail',
  '.github/workflows/release.yml',
  'npm run guardrails'
)

if (process.exitCode && process.exitCode !== 0) {
  console.error('\nPolicy and release-hardening guardrails failed.')
  process.exit(process.exitCode)
}

console.log('\nPolicy and release-hardening guardrails passed.')
