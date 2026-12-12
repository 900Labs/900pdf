export type PanPoint = {
  x: number
  y: number
}

export type PanDelta = {
  x: number
  y: number
}

export type ScrollTarget = {
  scrollLeft: number
  scrollTop: number
}

export function getPanDelta(previous: PanPoint, current: PanPoint): PanDelta {
  return {
    x: previous.x - current.x,
    y: previous.y - current.y,
  }
}

export function applyPanDelta(target: ScrollTarget, delta: PanDelta): void {
  target.scrollLeft += delta.x
  target.scrollTop += delta.y
}
