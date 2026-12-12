#!/usr/bin/env node
import fs from 'node:fs'

const workflow = fs.readFileSync('.github/workflows/release.yml', 'utf8').replace(/\r\n?/g, '\n')
const preflight = workflow.split('\n  preflight:\n')[1]?.split('\n  build:\n')[0] ?? ''
const build = workflow.split('\n  build:\n')[1]?.split('\n  draft:\n')[0] ?? ''
const draft = workflow.split('\n  draft:\n')[1] ?? ''

function check(label, condition) {
  console.log(`${condition ? 'PASS' : 'FAIL'}: ${label}`)
  if (!condition) process.exitCode = 1
}

check('Release starts from version tags', workflow.includes('tags:\n      - "v*"'))
check(
  'Default token has read-only contents access',
  workflow.includes('permissions:\n  contents: read')
)
check(
  'Preflight checks version parity and exact-head main CI',
  preflight.includes('verify.py version') &&
    preflight.includes('head_sha="$commit"') &&
    preflight.includes('.conclusion == "success"')
)
check('Build waits for preflight', build.includes('needs: preflight'))
for (const [label, target] of [
  ['linux-x64', 'linux-x86_64'],
  ['windows-x64', 'windows-x86_64'],
  ['macos-x64', 'macos-x86_64'],
  ['macos-arm64', 'macos-aarch64'],
]) {
  check(
    `Matrix selects ${label} PDFium`,
    build.includes(`label: ${label}\n            pdfium_target: ${target}`)
  )
}
const ci = fs.readFileSync('.github/workflows/ci.yml', 'utf8')
for (const [name, source] of [
  ['CI', ci],
  ['Release', workflow],
]) {
  // The workflows use one block-style uses field per action step.
  const actions = [...source.matchAll(/^\s*-?\s*uses:\s+(\S+)/gm)]
  check(
    `${name} action references on uses lines are pinned to full commit SHAs`,
    actions.length > 0 && actions.every(([, action]) => /@[a-f0-9]{40}$/.test(action))
  )
}
check(
  'Release tests staging, native commands and build size',
  ['npm run guardrails\n', 'npm run test:e2e:native', 'npm run guardrails:bundle:ci'].every(
    command => build.includes(command)
  )
)
check(
  'CI tests both browser modes, both Mac renderers and Windows signing configuration',
  ['npm run test:e2e', 'npm run test:e2e:production', './scripts/release/test-windows.ps1'].every(
    command => ci.split(/\r?\n/).some(line => line.trim() === 'run: ' + command)
  ) && ci.includes('for arch in x86_64 aarch64')
)
check(
  'Build packages locally with Tauri',
  build.includes('npm run tauri build') &&
    ['deb,appimage', 'dmg', 'msi'].every(format => build.includes('--bundles ' + format))
)
const azureDownload = build.indexOf('Get-FileHash -LiteralPath $signer -Algorithm SHA256')
const azureCredentials = build.indexOf('secrets.AZURE_CLIENT_SECRET')
check(
  'Both Windows signing paths lead to the same pinned installer verification',
  azureDownload >= 0 &&
    azureCredentials > azureDownload &&
    build.indexOf('Verify Windows installer and installed executable') > azureCredentials &&
    build.includes('AZURE_TOKEN_CREDENTIALS: EnvironmentCredential') &&
    [...build.matchAll(/--bundles msi --config src-tauri\/tauri\.windows\.signing\.json/g)]
      .length === 2 &&
    [...build.matchAll(/secrets\.AZURE_CLIENT_SECRET/g)].length === 1
)
check(
  'Each builder verifies packages before uploading workflow artifacts',
  [...build.matchAll(/verify\.py verify/g)].length === 3 &&
    build.lastIndexOf('verify.py verify') < build.indexOf('uses: actions/upload-artifact@')
)
check(
  'Only the final job has release write access',
  !build.includes('contents: write') &&
    !preflight.includes('contents: write') &&
    draft.includes('contents: write') &&
    [...workflow.matchAll(/contents: write/g)].length === 1
)
check(
  'Only the final job uses GitHub Releases',
  !build.includes('gh release') &&
    !preflight.includes('gh release') &&
    [...workflow.matchAll(/gh release /g)].length === 1
)
check(
  'Draft requires the full matrix and rechecks artifacts before attachment',
  draft.includes('needs: [preflight, build]') &&
    draft.indexOf('verify.py collect') >= 0 &&
    draft.indexOf('verify.py collect') < draft.indexOf('gh release create')
)
check(
  'Release creation is draft-only and does not create tags',
  draft.includes('--verify-tag --draft')
)
