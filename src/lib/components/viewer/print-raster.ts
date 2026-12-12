import type { PageDimensions, PdfFormField } from '$lib/api/pdf/index.js'
import type { PrintFormError } from '../print-events.js'

type WidgetRect = PdfFormField['widgets'][number]['rect']

function overlaps(first: WidgetRect, second: WidgetRect): boolean {
  return (
    first.left < second.right &&
    second.left < first.right &&
    first.bottom < second.top &&
    second.bottom < first.top
  )
}

export function getPrintFormError(
  pageIndices: number[],
  fieldsByPage: ReadonlyMap<number, PdfFormField[]>,
  fields: PdfFormField[]
): PrintFormError | undefined {
  const selectedPages = new Set(pageIndices)
  const replacements = new Set(pageIndices.flatMap(pageIndex => fieldsByPage.get(pageIndex) ?? []))
  if (replacements.size === 0) return

  const retainedByPage = new Map<number, WidgetRect[]>()
  for (const field of fields) {
    if (replacements.has(field)) continue
    for (const widget of field.widgets) {
      if (!selectedPages.has(widget.pageIndex)) continue
      const rects = retainedByPage.get(widget.pageIndex) ?? []
      rects.push(widget.rect)
      retainedByPage.set(widget.pageIndex, rects)
    }
  }

  for (const field of replacements) {
    for (const widget of field.widgets) {
      if (!selectedPages.has(widget.pageIndex)) continue
      if (widget.clipped) return 'forms.printClipped'
      if (retainedByPage.get(widget.pageIndex)?.some(rect => overlaps(widget.rect, rect))) {
        return 'forms.printOverlap'
      }
    }
  }
}

// Replace the saved appearances only where FormLayer supplies current values.
// Using the underlying PDF preserves lines and text behind transparent widgets.
// Everywhere else the regular render retains signatures and unsupported fields.
export async function preparePrintRaster(
  src: string,
  background: string,
  dimensions: PageDimensions,
  pageIndex: number,
  fields: PdfFormField[]
): Promise<string> {
  const widgets = fields.flatMap(field =>
    field.widgets.filter(widget => widget.pageIndex === pageIndex)
  )
  if (!widgets.length) return src

  const image = new Image()
  const page = new Image()
  image.src = src
  page.src = background
  await Promise.all([image.decode(), page.decode()])
  if (image.naturalWidth !== page.naturalWidth || image.naturalHeight !== page.naturalHeight) {
    throw new Error('Form and page rasters differ in size')
  }
  const canvas = document.createElement('canvas')
  canvas.width = image.naturalWidth
  canvas.height = image.naturalHeight
  const context = canvas.getContext('2d')
  if (!context) throw new Error('Cannot prepare form fields for printing')
  context.drawImage(image, 0, 0)
  context.beginPath()
  const sx = canvas.width / dimensions.width
  const sy = canvas.height / dimensions.height
  for (const { rect } of widgets) {
    // Widget bounds are already rotated and cropped, with a bottom-left origin.
    const left = Math.floor(rect.left * sx)
    const top = Math.floor((dimensions.height - rect.top) * sy)
    const right = Math.ceil(rect.right * sx)
    const bottom = Math.ceil((dimensions.height - rect.bottom) * sy)
    context.rect(left, top, right - left, bottom - top)
  }
  context.clip()
  context.globalCompositeOperation = 'copy'
  context.drawImage(page, 0, 0)
  const result = canvas.toDataURL('image/png')
  if (result === 'data:,') throw new Error('Cannot encode the printed form')
  return result
}
