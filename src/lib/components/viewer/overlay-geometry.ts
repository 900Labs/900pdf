import type { PageTextLayer } from '$lib/api/pdf/index.js'

// Native positions already include the crop and rotation. Orient the contents
// within that display rectangle, keeping its centre fixed in screen and print.
export function overlayStyle(
  left: number,
  top: number,
  width: number,
  height: number,
  rotation: PageTextLayer['rotation'] = 0,
  sizeText = false
): string {
  const sideways = rotation === 90 || rotation === 270
  const w = sideways ? height : width
  const h = sideways ? width : height
  const x = left + (width - w) / 2
  const y = top + (height - h) / 2
  const style = `left:${x}px;top:${y}px;width:${w}px;height:${h}px;`
  return (
    style +
    (rotation ? `transform:rotate(${rotation}deg);` : '') +
    (sizeText ? `font-size:${h}px;` : '')
  )
}
