#!/usr/bin/env node
import fs from 'node:fs'
import path from 'node:path'

const repoRoot = process.cwd()
const isCiMode = process.argv.includes('--ci')
const buildRoot = path.join(repoRoot, 'build')

const BUDGETS = {
  maxTotalBuildBytes: 6 * 1024 * 1024,
  maxTotalJsBytes: 1024 * 1024,
  maxLargestJsChunkBytes: 400 * 1024,
  maxTotalCssBytes: 250 * 1024,
  maxTotalHtmlBytes: 180 * 1024,
}

function bytesToKiB(bytes) {
  return `${(bytes / 1024).toFixed(1)} KiB`
}

function fail(message) {
  console.error(`FAIL: ${message}`)
  process.exitCode = 1
}

function pass(message) {
  console.log(`PASS: ${message}`)
}

function walk(dir, out = []) {
  for (const entry of fs.readdirSync(dir, { withFileTypes: true })) {
    const fullPath = path.join(dir, entry.name)
    if (entry.isDirectory()) {
      walk(fullPath, out)
    } else if (entry.isFile()) {
      out.push(fullPath)
    }
  }
  return out
}

console.log('Running build-budget guardrails...')

if (!fs.existsSync(buildRoot)) {
  const message = 'No build/ directory found. Run `npm run build` before checking bundle budgets.'
  if (isCiMode) {
    fail(message)
    process.exit(process.exitCode ?? 1)
  } else {
    console.warn(`WARN: ${message} Skipping in non-CI mode.`)
    process.exit(0)
  }
}

const files = walk(buildRoot)

let totalBytes = 0
let totalJsBytes = 0
let largestJsChunkBytes = 0
let totalCssBytes = 0
let totalHtmlBytes = 0

for (const file of files) {
  const size = fs.statSync(file).size
  totalBytes += size

  if (file.endsWith('.js')) {
    totalJsBytes += size
    if (size > largestJsChunkBytes) {
      largestJsChunkBytes = size
    }
    continue
  }

  if (file.endsWith('.css')) {
    totalCssBytes += size
    continue
  }

  if (file.endsWith('.html')) {
    totalHtmlBytes += size
  }
}

if (totalBytes > BUDGETS.maxTotalBuildBytes) {
  fail(
    `Total build size ${bytesToKiB(totalBytes)} exceeds budget ${bytesToKiB(BUDGETS.maxTotalBuildBytes)}.`
  )
} else {
  pass(`Total build size ${bytesToKiB(totalBytes)} within budget.`)
}

if (totalJsBytes > BUDGETS.maxTotalJsBytes) {
  fail(
    `Total JS size ${bytesToKiB(totalJsBytes)} exceeds budget ${bytesToKiB(BUDGETS.maxTotalJsBytes)}.`
  )
} else {
  pass(`Total JS size ${bytesToKiB(totalJsBytes)} within budget.`)
}

if (largestJsChunkBytes > BUDGETS.maxLargestJsChunkBytes) {
  fail(
    `Largest JS chunk ${bytesToKiB(largestJsChunkBytes)} exceeds budget ` +
      `${bytesToKiB(BUDGETS.maxLargestJsChunkBytes)}.`
  )
} else {
  pass(`Largest JS chunk ${bytesToKiB(largestJsChunkBytes)} within budget.`)
}

if (totalCssBytes > BUDGETS.maxTotalCssBytes) {
  fail(
    `Total CSS size ${bytesToKiB(totalCssBytes)} exceeds budget ${bytesToKiB(BUDGETS.maxTotalCssBytes)}.`
  )
} else {
  pass(`Total CSS size ${bytesToKiB(totalCssBytes)} within budget.`)
}

if (totalHtmlBytes > BUDGETS.maxTotalHtmlBytes) {
  fail(
    `Total HTML size ${bytesToKiB(totalHtmlBytes)} exceeds budget ${bytesToKiB(BUDGETS.maxTotalHtmlBytes)}.`
  )
} else {
  pass(`Total HTML size ${bytesToKiB(totalHtmlBytes)} within budget.`)
}

if (process.exitCode && process.exitCode !== 0) {
  console.error('\nBuild-budget guardrails failed.')
  process.exit(process.exitCode)
}

console.log('\nBuild-budget guardrails passed.')
