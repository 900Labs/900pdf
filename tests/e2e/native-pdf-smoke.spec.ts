import path from 'node:path'

import { expect, test } from '@playwright/test'

test.skip(
  process.env.NINEHUNDREDPDF_NATIVE_E2E !== '1',
  'Set NINEHUNDREDPDF_NATIVE_E2E=1 only when this spec is attached to a Tauri webview.'
)

test('native PDF API opens, renders, searches, exports, and closes a real fixture', async ({
  page,
}, testInfo) => {
  await page.goto('/')

  const fixturePath = path.resolve('tests/fixtures/native-smoke.pdf')
  const outputPath = testInfo.outputPath('native-smoke.txt')

  const result = await page.evaluate(
    async ({ fixturePath, outputPath }) => {
      const pdfApi = await import('/src/lib/api/pdf/index.ts')
      const opened = await pdfApi.openFile(fixturePath)

      try {
        const dimensions = await pdfApi.getPageDimensions(opened.docId, 0)
        const rendered = await pdfApi.renderPage(opened.docId, 0, 96)
        const matches = await pdfApi.searchDocument(opened.docId, 'Native Smoke', false)
        const exportedPath = await pdfApi.exportText(opened.docId, outputPath)
        const extractedText = await pdfApi.extractPageText(opened.docId, 0)

        return {
          docId: opened.docId,
          fileName: opened.fileName,
          pageCount: opened.pageCount,
          dimensions,
          rendered,
          matchCount: matches.length,
          firstMatchPage: matches[0]?.pageIndex,
          firstMatchBounds: matches[0]?.bounds.length ?? 0,
          exportedPath,
          extractedText,
        }
      } finally {
        await pdfApi.closeDocument(opened.docId)
      }
    },
    { fixturePath, outputPath }
  )

  expect(result.docId).toBeTruthy()
  expect(result.fileName).toBe('native-smoke.pdf')
  expect(result.pageCount).toBe(1)
  expect(result.dimensions.width).toBeGreaterThan(500)
  expect(result.dimensions.height).toBeGreaterThan(700)
  expect(result.rendered.width).toBeGreaterThan(700)
  expect(result.rendered.height).toBeGreaterThan(900)
  expect(result.rendered.data).toMatch(/^iVBORw0KGgo/)
  expect(result.matchCount).toBe(1)
  expect(result.firstMatchPage).toBe(0)
  expect(result.firstMatchBounds).toBeGreaterThan(0)
  expect(result.exportedPath).toBe(outputPath)
  expect(result.extractedText).toContain('900PDF')
  expect(result.extractedText).toContain('Native Smoke')
})
