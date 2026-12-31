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
check(
  'One validated platform selection controls the builds and the required downloads',
  preflight.includes("vars.RELEASE_PROFILE || 'all'") &&
    preflight.includes('verify.py matrix "$RELEASE_PROFILE"') &&
    build.includes('matrix: ${{ fromJSON(needs.preflight.outputs.matrix) }}') &&
    build.includes('PDFIUM_TARGET: ${{ matrix.pdfium_target }}') &&
    draft.includes('RELEASE_PROFILE: ${{ needs.preflight.outputs.profile }}') &&
    draft.includes(
      'collect downloads draft-assets "$RELEASE_TAG" "$RELEASE_COMMIT" --profile "$RELEASE_PROFILE"'
    )
)
const rehearsal = fs
  .readFileSync('.github/workflows/installer-checks.yml', 'utf8')
  .replace(/\r\n?/g, '\n')
check(
  'Installer checks build every target without release credentials or uploads',
  rehearsal.includes('permissions:\n  contents: read') &&
    rehearsal.includes('verify.py matrix all') &&
    rehearsal.includes('matrix: ${{ fromJSON(needs.plan.outputs.matrix) }}') &&
    ['rehearse-linux.sh', 'rehearse-windows.ps1', 'rehearse_macos.py'].every(name =>
      rehearsal.includes('scripts/release/' + name)
    ) &&
    !/secrets(?:\.|\[)|: write|upload-artifact|gh release|pull_request_target/i.test(rehearsal) &&
    !workflow.includes('scripts/release/rehearse')
)
const downloads = fs
  .readFileSync('.github/workflows/unsigned-installers.yml', 'utf8')
  .replace(/\r\n?/g, '\n')
check(
  'Only v1.0.0 uses the separate desktop downloads workflow',
  workflow.includes('tags:\n      - "v*"\n      - "!v1.0.0"') &&
    downloads.includes('RELEASE_TAG: v1.0.0\n') &&
    !workflow.includes('scripts/release/unsigned')
)
check(
  'Desktop downloads require reviewed main and never use publisher credentials',
  downloads.includes('permissions:\n  contents: read') &&
    downloads.includes('test "$GITHUB_REF" = refs/heads/main') &&
    downloads.includes('test "$REVIEWED_SHA" = "$RELEASE_COMMIT"') &&
    downloads.includes('.conclusion == "success"') &&
    downloads.includes('head_sha="$RELEASE_COMMIT"') &&
    downloads.includes('needs: plan') &&
    !/secrets(?:\.|\[)|: write|gh release|pull_request_target|rehearse-/.test(downloads)
)
check(
  'Only a manual run can upload the checked files from the staging directory',
  (downloads.match(/uses: actions\/upload-artifact@/g) ?? []).length === 1 &&
    downloads.includes(
      "if: github.event_name == 'workflow_dispatch' && github.ref == 'refs/heads/main'\n        uses: actions/upload-artifact@"
    ) &&
    downloads.includes('path: staged/\n          if-no-files-found: error') &&
    downloads.includes('verify.py matrix all') &&
    downloads.includes('build_privacy.py check') &&
    downloads.includes('unsigned_assets.py record staged') &&
    downloads.indexOf('unsigned_assets.py record') <
      downloads.indexOf('uses: actions/upload-artifact@') &&
    ['unsigned-linux.sh', 'unsigned-windows.ps1', 'unsigned_macos.py'].every(name =>
      downloads.includes('scripts/release/' + name)
    )
)
const linuxCheck = fs.readFileSync('scripts/release/rehearse-linux.sh', 'utf8')
const installSmoke = fs.readFileSync('scripts/release/linux-install-smoke.sh', 'utf8')
const guests = fs.readFileSync('scripts/release/linux-compat.sh', 'utf8')
const guestCheck = fs
  .readFileSync('scripts/release/linux-compat-container.sh', 'utf8')
  .replace(/\r\n?/g, '\n')
const smoke = fs.readFileSync('scripts/release/linux-compat-smoke.sh', 'utf8')
const inspection = guestCheck.indexOf('\ncheck_delivery\n')
const install = guestCheck.indexOf('case "$format"')
const purge = guestCheck.indexOf('dpkg --purge')
check(
  'Linux rehearsal collects the signed files before installing the Debian package',
  linuxCheck.includes('verify.py collect') &&
    linuxCheck.includes('--profile linux-only') &&
    linuxCheck.indexOf('verify.py verify') >= 0 &&
    linuxCheck.indexOf('verify.py verify') < linuxCheck.indexOf('verify.py collect') &&
    linuxCheck.indexOf('verify.py collect') < linuxCheck.indexOf('linux-install-smoke.sh') &&
    !linuxCheck.includes('--unsigned') &&
    installSmoke.includes('dpkg --install') &&
    rehearsal.includes('poppler-utils')
)
check(
  'Each offline Linux runtime verifies the delivery before use and after the checks',
  ['ubuntu:22.04', 'ubuntu:24.04', 'debian:12'].every(base =>
    guests.includes('rehearse_base ' + base)
  ) &&
    guests.includes('--network none') &&
    guests.includes('dst=/probe,readonly') &&
    guestCheck.includes('check_linux_delivery.py') &&
    inspection >= 0 &&
    inspection < install &&
    install < purge &&
    purge < guestCheck.lastIndexOf('\ncheck_delivery\n')
)
check(
  'Linux guests run the installed document workflow with an independent reader',
  guests.includes('smoke_packaged_workflow.py') &&
    guestCheck.includes('linux-compat-smoke.sh') &&
    smoke.includes('smoke_packaged_workflow.py') &&
    smoke.includes('python3 -B "$workflow_check" "$launcher"') &&
    fs.readFileSync('scripts/release/linux-compat.Dockerfile', 'utf8').includes('poppler-utils')
)
const ci = fs.readFileSync('.github/workflows/ci.yml', 'utf8')
for (const [name, source] of [
  ['CI', ci],
  ['Installer checks', rehearsal],
  ['Desktop downloads', downloads],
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
check(
  'Linux release and rehearsal use the same AppImage packaging before signing',
  [build, rehearsal].every(job => {
    const bundle = job.indexOf('--bundles deb,appimage')
    const packageStep = job.indexOf('python -B scripts/release/appimage.py')
    const sign = job.indexOf(
      job === build ? 'LINUX_GPG_PRIVATE_KEY:' : 'bash scripts/release/rehearse-linux.sh'
    )
    return (
      bundle >= 0 && packageStep > bundle && sign > packageStep && job.includes('squashfs-tools')
    )
  })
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
  'Draft requires the selected matrix and rechecks artifacts before attachment',
  draft.includes('needs: [preflight, build]') &&
    draft.indexOf('verify.py collect') >= 0 &&
    draft.indexOf('verify.py collect') < draft.indexOf('gh release create')
)
check(
  'Release creation is draft-only and does not create tags',
  draft.includes('--verify-tag --draft')
)
