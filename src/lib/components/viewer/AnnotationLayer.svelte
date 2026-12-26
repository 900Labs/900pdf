<script lang="ts">
  import { onDestroy } from 'svelte'
  import { annotationStore } from '$lib/stores/app.js'
  import {
    annotationToolStore,
    isContinuousAnnotationTool,
    TOOL_TO_ANNOTATION_TYPE,
  } from '$lib/stores/annotations/annotationToolStore.js'
  import { hexToRgba } from '$lib/utils/color/index.js'
  import { t } from '$lib/i18n/index.js'
  import type { TranslationKey } from '$lib/i18n/index.js'
  import type { Annotation, AnnotationBounds } from '$lib/api/annotations/index.js'
  import type { PageTextLayer, TextBounds } from '$lib/api/pdf/index.js'
  import {
    decodeSignatureAnnotationContent,
    signatureAnnotationDisplayText,
    type SignatureAnnotationPayload,
  } from '$lib/signatures/signature-content.js'
  import { getTextHighlightBounds } from './highlight-geometry.js'
  import { getPanDelta, type PanPoint } from './pan.js'
  import { overlayTextSize } from '$lib/signatures/overlay-fit.js'

  interface Props {
    pageIndex: number
    pageWidth: number
    pageHeight: number
    pdfWidth: number
    pdfHeight: number
    annotations: Annotation[]
    textLayer?: PageTextLayer | null
    searchHighlights?: { bounds: TextBounds[]; activeLocalIndex: number } | null
    onPanBy: (deltaX: number, deltaY: number) => void
    printOnly?: boolean
  }

  import { freehandBounds, transformStroke } from './freehand.js'

  const {
    pageIndex,
    pageWidth,
    pageHeight,
    pdfWidth,
    pdfHeight,
    annotations,
    textLayer = null,
    searchHighlights = null,
    onPanBy,
    printOnly = false,
  }: Props = $props()

  const arrowMarkerId = $derived(`arrowhead-${printOnly ? 'print-' : ''}${pageIndex}`)
  const scaleX = $derived(pageWidth / pdfWidth)
  const scaleY = $derived(pageHeight / pdfHeight)

  /**
   * Converts an `AnnotationBounds` in PDF-space to an SVG rect in screen-space.
   *
   * PDF origin is bottom-left; SVG origin is top-left.
   * PDF y increases upward; SVG y increases downward.
   *
   * @param bounds - Annotation bounds in PDF points.
   * @returns An object with `x`, `y`, `width`, `height` in SVG pixels.
   */
  function boundsToSvg(bounds: AnnotationBounds): { x: number; y: number; w: number; h: number } {
    const x = bounds.x * scaleX
    const w = bounds.width * scaleX
    const h = bounds.height * scaleY
    // Flip Y: SVG top = PDF bottom + height
    const y = pageHeight - (bounds.y + bounds.height) * scaleY
    return { x, y, w, h }
  }

  /**
   * Converts a mouse event position (relative to the SVG element) to PDF-space
   * coordinates.
   *
   * @param svgX - X in SVG/screen pixels.
   * @param svgY - Y in SVG/screen pixels.
   * @returns `{ x, y }` in PDF points, with PDF origin at bottom-left.
   */
  function screenToPdf(svgX: number, svgY: number): { x: number; y: number } {
    return {
      x: svgX / scaleX,
      y: (pageHeight - svgY) / scaleY,
    }
  }

  function clientToPdf(e: MouseEvent): { x: number; y: number } {
    if (!svgEl) return { x: 0, y: 0 }
    const rect = svgEl.getBoundingClientRect()
    return screenToPdf(e.clientX - rect.left, e.clientY - rect.top)
  }

  function clampBoundsToPage(bounds: AnnotationBounds): AnnotationBounds {
    const width = Math.max(8, Math.min(bounds.width, pdfWidth))
    const height = Math.max(8, Math.min(bounds.height, pdfHeight))
    return {
      x: Math.max(0, Math.min(bounds.x, pdfWidth - width)),
      y: Math.max(0, Math.min(bounds.y, pdfHeight - height)),
      width,
      height,
    }
  }

  function clampResizeBoundsToPage(bounds: {
    left: number
    right: number
    bottom: number
    top: number
  }): AnnotationBounds {
    const left = Math.max(0, Math.min(bounds.left, pdfWidth - 8))
    const right = Math.max(left + 8, Math.min(bounds.right, pdfWidth))
    const bottom = Math.max(0, Math.min(bounds.bottom, pdfHeight - 8))
    const top = Math.max(bottom + 8, Math.min(bounds.top, pdfHeight))
    return {
      x: left,
      y: bottom,
      width: right - left,
      height: top - bottom,
    }
  }

  function boundsForAnnotation(annotation: Annotation): AnnotationBounds {
    return activeTransform?.annotationId === annotation.id && transformBounds
      ? transformBounds
      : annotation.bounds
  }

  let isDrawing = $state(false)
  let isPanning = $state(false)
  let panLastPoint = $state<PanPoint | null>(null)
  let drawStart = $state<{ x: number; y: number } | null>(null)
  let drawCurrent = $state<{ x: number; y: number } | null>(null)
  let freehandPath = $state<string>('')

  let freehandPathBuffer = ''
  let freehandPoints: { x: number; y: number }[] = []
  let lastDrawPdf: { x: number; y: number } | null = null
  let freehandRaf: number | null = null

  function scheduleFreehandFlush(): void {
    if (freehandRaf !== null) return
    freehandRaf = requestAnimationFrame(flushFreehand)
  }

  function flushFreehand(): void {
    freehandRaf = null
    freehandPath = freehandPathBuffer
    if (lastDrawPdf) drawCurrent = lastDrawPdf
  }

  function cancelFreehandFlush(): void {
    if (freehandRaf !== null) {
      cancelAnimationFrame(freehandRaf)
      freehandRaf = null
    }
  }
  let activeTransform = $state<{
    annotationId: string
    mode: 'move' | 'resize-nw' | 'resize-ne' | 'resize-sw' | 'resize-se'
    startPdf: { x: number; y: number }
    originalBounds: AnnotationBounds
  } | null>(null)
  let transformBounds = $state<AnnotationBounds | null>(null)

  const inProgressBounds = $derived.by<AnnotationBounds | null>(() => {
    if (!drawStart || !drawCurrent) return null
    const x = Math.min(drawStart.x, drawCurrent.x)
    const y = Math.min(drawStart.y, drawCurrent.y)
    const width = Math.abs(drawCurrent.x - drawStart.x)
    const height = Math.abs(drawCurrent.y - drawStart.y)
    return { x, y, width, height }
  })

  let svgEl: SVGSVGElement | null = null

  function getClientPoint(e: MouseEvent | TouchEvent): PanPoint {
    return 'touches' in e
      ? { x: e.touches[0].clientX, y: e.touches[0].clientY }
      : { x: e.clientX, y: e.clientY }
  }

  function getRelativePos(e: MouseEvent | TouchEvent): { x: number; y: number } {
    if (!svgEl) return { x: 0, y: 0 }
    const rect = svgEl.getBoundingClientRect()
    const { x: clientX, y: clientY } = getClientPoint(e)
    return { x: clientX - rect.left, y: clientY - rect.top }
  }

  function stopPanning(): void {
    isPanning = false
    panLastPoint = null
  }

  function onPointerDown(e: MouseEvent) {
    const tool = annotationToolStore.activeTool

    if (tool === 'select') {
      return
    }

    if (tool === 'hand') {
      isPanning = true
      panLastPoint = getClientPoint(e)
      e.preventDefault()
      return
    }

    if (annotationStore.isReplayingHistory) return
    isDrawing = true
    const pos = getRelativePos(e)
    const pdfPos = screenToPdf(pos.x, pos.y)
    drawStart = pdfPos
    drawCurrent = pdfPos
    lastDrawPdf = pdfPos
    freehandPoints = [pdfPos]
    freehandPathBuffer = `M ${pos.x} ${pos.y}`
    freehandPath = freehandPathBuffer
    e.preventDefault()
  }

  function onPointerMove(e: MouseEvent) {
    if (isPanning) {
      if (annotationToolStore.activeTool !== 'hand' || !panLastPoint) {
        stopPanning()
        return
      }
      const nextPoint = getClientPoint(e)
      const delta = getPanDelta(panLastPoint, nextPoint)
      onPanBy(delta.x, delta.y)
      panLastPoint = nextPoint
      e.preventDefault()
      return
    }

    if (!isDrawing) return
    const pos = getRelativePos(e)
    const pdfPos = screenToPdf(pos.x, pos.y)
    if (annotationToolStore.activeTool === 'draw') {
      if (freehandPoints.length < 10000) {
        freehandPoints.push(pdfPos)
        freehandPathBuffer += ` L ${pos.x} ${pos.y}`
      }
      lastDrawPdf = pdfPos
      scheduleFreehandFlush()
    } else {
      drawCurrent = pdfPos
    }
    e.preventDefault()
  }

  async function onPointerUp(e: MouseEvent) {
    if (isPanning) {
      stopPanning()
      e.preventDefault()
      return
    }

    if (!isDrawing || !drawStart || !drawCurrent) {
      isDrawing = false
      cancelFreehandFlush()
      return
    }
    isDrawing = false
    cancelFreehandFlush()
    flushFreehand()

    const tool = annotationToolStore.activeTool
    const annotationType = TOOL_TO_ANNOTATION_TYPE[tool]
    if (!annotationType) return

    const bounds: AnnotationBounds = {
      x: Math.min(drawStart.x, drawCurrent.x),
      y: Math.min(drawStart.y, drawCurrent.y),
      width: Math.abs(drawCurrent.x - drawStart.x),
      height: Math.abs(drawCurrent.y - drawStart.y),
    }

    if (tool === 'draw' && freehandPoints.length === 1) freehandPoints.push(freehandPoints[0])
    if (tool === 'draw' && freehandPoints.length > 1) {
      Object.assign(bounds, freehandBounds(freehandPoints))
    }

    // Don't create tiny zero-size annotations
    if (tool !== 'draw' && bounds.width < 2 && bounds.height < 2) {
      drawStart = null
      drawCurrent = null
      return
    }

    const highlightBounds = tool === 'highlight' ? getTextHighlightBounds(textLayer, bounds) : []
    const boundsToCreate = highlightBounds.length > 0 ? highlightBounds : [bounds]
    const shouldKeepToolActive = isContinuousAnnotationTool(tool)

    const stroke = tool === 'draw' && freehandPoints.length > 1 ? freehandPoints : undefined
    drawStart = null
    drawCurrent = null
    freehandPath = ''
    freehandPathBuffer = ''
    freehandPoints = []
    lastDrawPdf = null

    if (annotationStore.isReplayingHistory) return
    try {
      await annotationStore.createAnnotations(
        boundsToCreate.map(nextBounds => ({
          pageIndex,
          annotationType,
          color: annotationToolStore.activeColor,
          bounds: nextBounds,
          ...(tool === 'text-note' ? { content: '' } : {}),
          ...(stroke ? { stroke } : {}),
        })),
        { select: !shouldKeepToolActive }
      )
    } catch (error) {
      console.error('[AnnotationLayer] Failed to create annotation:', error)
    }
  }

  function onAnnotationClick(e: MouseEvent, ann: Annotation) {
    if (annotationToolStore.activeTool !== 'select') return
    e.stopPropagation()
    annotationStore.selectAnnotation(ann.id)
  }

  function onAnnotationKeyDown(e: KeyboardEvent, ann: Annotation): void {
    if (e.key !== 'Enter' && e.key !== ' ') return
    if (annotationToolStore.activeTool !== 'select') return
    e.preventDefault()
    e.stopPropagation()
    annotationStore.selectAnnotation(ann.id)
  }

  async function onKeyDown(e: KeyboardEvent): Promise<void> {
    if ((e.key === 'Delete' || e.key === 'Backspace') && annotationStore.selectedId) {
      e.preventDefault()
      e.stopPropagation()
      await annotationStore.deleteSelected()
    }
  }

  function onAnnotationPointerDown(
    e: MouseEvent,
    ann: Annotation,
    mode: 'move' | 'resize-nw' | 'resize-ne' | 'resize-sw' | 'resize-se'
  ): void {
    if (annotationToolStore.activeTool !== 'select' || annotationStore.isReplayingHistory) return
    e.preventDefault()
    e.stopPropagation()
    annotationStore.selectAnnotation(ann.id)
    activeTransform = {
      annotationId: ann.id,
      mode,
      startPdf: clientToPdf(e),
      originalBounds: { ...ann.bounds },
    }
    transformBounds = { ...ann.bounds }
    window.addEventListener('mousemove', onAnnotationTransformMove)
    window.addEventListener('mouseup', onAnnotationTransformUp)
  }

  function nextTransformBounds(currentPdf: { x: number; y: number }): AnnotationBounds | null {
    if (!activeTransform) return null
    const { mode, startPdf, originalBounds } = activeTransform

    if (mode === 'move') {
      return clampBoundsToPage({
        ...originalBounds,
        x: originalBounds.x + currentPdf.x - startPdf.x,
        y: originalBounds.y + currentPdf.y - startPdf.y,
      })
    }

    let left = originalBounds.x
    let right = originalBounds.x + originalBounds.width
    let bottom = originalBounds.y
    let top = originalBounds.y + originalBounds.height

    const corner = mode.replace('resize-', '')
    if (corner.includes('w')) left = Math.min(currentPdf.x, right - 8)
    if (corner.includes('e')) right = Math.max(currentPdf.x, left + 8)
    if (corner.includes('s')) bottom = Math.min(currentPdf.y, top - 8)
    if (corner.includes('n')) top = Math.max(currentPdf.y, bottom + 8)

    return clampResizeBoundsToPage({ left, right, bottom, top })
  }

  function onAnnotationTransformMove(e: MouseEvent): void {
    if (!activeTransform) return
    e.preventDefault()
    transformBounds = nextTransformBounds(clientToPdf(e))
  }

  async function onAnnotationTransformUp(e: MouseEvent): Promise<void> {
    if (!activeTransform) return
    e.preventDefault()

    const transform = activeTransform
    const finalBounds = transformBounds
    activeTransform = null
    transformBounds = null
    window.removeEventListener('mousemove', onAnnotationTransformMove)
    window.removeEventListener('mouseup', onAnnotationTransformUp)

    if (!finalBounds || annotationStore.isReplayingHistory) return
    const changed =
      finalBounds.x !== transform.originalBounds.x ||
      finalBounds.y !== transform.originalBounds.y ||
      finalBounds.width !== transform.originalBounds.width ||
      finalBounds.height !== transform.originalBounds.height
    if (!changed) return

    try {
      const annotation = annotationStore.items.find(a => a.id === transform.annotationId)
      const stroke = annotation?.stroke
        ? transformStroke(annotation.stroke, transform.originalBounds, finalBounds)
        : undefined
      await annotationStore.updateAnnotation(transform.annotationId, {
        bounds: finalBounds,
        ...(stroke ? { stroke } : {}),
      })
    } catch (error) {
      console.error('[AnnotationLayer] Failed to transform annotation:', error)
    }
  }

  onDestroy(() => {
    cancelFreehandFlush()
    if (typeof window === 'undefined') return
    window.removeEventListener('mousemove', onAnnotationTransformMove)
    window.removeEventListener('mouseup', onAnnotationTransformUp)
  })

  /**
   * Returns the opacity for a given annotation type.
   * Highlights are very transparent; shapes are more opaque.
   */
  function annotationOpacity(type: Annotation['annotationType']): number {
    switch (type) {
      case 'Highlight':
        return 0.35
      case 'Underline':
        return 0.9
      case 'Strikethrough':
        return 0.9
      case 'Redaction':
        return 0.72
      default:
        return 0.7
    }
  }

  function signaturePreviewOpacity(
    payload: SignatureAnnotationPayload | null,
    fallbackOpacity: number
  ): number {
    if (!payload) return fallbackOpacity
    if (payload.opacity !== null) return payload.opacity
    if (payload.kind === 'watermark') return 0.18
    return payload.kind === 'signature' || payload.kind === 'initials' ? 1 : fallbackOpacity
  }

  const ANNOTATION_TYPE_KEYS: Record<Annotation['annotationType'], TranslationKey> = {
    Highlight: 'annotations.highlight',
    Underline: 'annotations.underline',
    Strikethrough: 'annotations.strikethrough',
    FreehandDraw: 'annotations.freehand',
    TextNote: 'annotations.textNote',
    Rectangle: 'annotations.rectangle',
    Circle: 'annotations.circle',
    Arrow: 'annotations.arrow',
    Stamp: 'annotations.stamp',
    Redaction: 'annotations.redaction',
  }

  function annotationLabel(type: Annotation['annotationType']): string {
    return t(ANNOTATION_TYPE_KEYS[type])
  }
</script>

<!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
<!-- svelte-ignore a11y_no_noninteractive_tabindex -->
<svg
  bind:this={svgEl}
  class="annotation-layer"
  class:annotation-layer-select-mode={annotationToolStore.activeTool === 'select'}
  width={pageWidth}
  height={pageHeight}
  viewBox="0 0 {pageWidth} {pageHeight}"
  xmlns="http://www.w3.org/2000/svg"
  role="application"
  aria-label={t('accessibility.documentViewer')}
  tabindex={annotationStore.selectedId ? 0 : -1}
  onmousedown={onPointerDown}
  onmousemove={onPointerMove}
  onmouseup={onPointerUp}
  onmouseleave={onPointerUp}
  onkeydown={onKeyDown}
  style:cursor={annotationToolStore.activeTool === 'hand'
    ? isPanning
      ? 'grabbing'
      : 'grab'
    : annotationToolStore.activeTool === 'select'
      ? 'default'
      : 'crosshair'}
>
  <defs>
    <marker id={arrowMarkerId} markerWidth="6" markerHeight="6" refX="5" refY="3" orient="auto">
      <path d="M0 0 L6 3 L0 6 z" fill="currentColor" />
    </marker>
  </defs>

  {#if searchHighlights && searchHighlights.bounds.length > 0}
    <g class="search-highlight-layer" aria-hidden="true">
      {#each searchHighlights.bounds as bound, i (i)}
        {@const r = boundsToSvg(bound)}
        <rect
          x={r.x}
          y={r.y}
          width={r.w}
          height={r.h}
          fill={i === searchHighlights.activeLocalIndex
            ? 'rgba(255, 145, 0, 0.45)'
            : 'rgba(255, 213, 79, 0.3)'}
          pointer-events="none"
        />
      {/each}
    </g>
  {/if}

  {#each annotations as ann (ann.id)}
    {@const svgBounds = boundsToSvg(boundsForAnnotation(ann))}
    {@const isSelected = annotationStore.selectedId === ann.id}
    {@const opacity = annotationOpacity(ann.annotationType)}
    {@const color = ann.color}
    {@const signaturePayload = decodeSignatureAnnotationContent(ann.content)}
    {@const overlayRole = signaturePayload?.kind ?? 'stamp'}
    {@const overlayText = (
      ann.content === null ? 'STAMP' : signatureAnnotationDisplayText(ann.content)
    ).replace(/[\r\n]/g, ' ')}
    {@const overlayFontSize =
      ann.annotationType === 'Stamp' && signaturePayload?.mode !== 'image'
        ? overlayTextSize(overlayRole, overlayText, svgBounds.w / scaleX, svgBounds.h / scaleY) *
          scaleY
        : 0}

    <!-- svelte-ignore a11y_click_events_have_key_events -->
    <g
      class="annotation-shape"
      class:annotation-selected-shape={isSelected}
      role="button"
      aria-label={annotationLabel(ann.annotationType)}
      aria-pressed={isSelected}
      onclick={e => onAnnotationClick(e, ann)}
      onmousedown={e => onAnnotationPointerDown(e, ann, 'move')}
      tabindex={annotationToolStore.activeTool === 'select' ? 0 : -1}
      onkeydown={e => onAnnotationKeyDown(e, ann)}
    >
      {#if ann.annotationType === 'Highlight'}
        <rect
          x={svgBounds.x}
          y={svgBounds.y}
          width={svgBounds.w}
          height={svgBounds.h}
          fill={hexToRgba(color, opacity)}
          rx="1"
        />
      {:else if ann.annotationType === 'Underline'}
        <line
          x1={svgBounds.x}
          y1={svgBounds.y + svgBounds.h}
          x2={svgBounds.x + svgBounds.w}
          y2={svgBounds.y + svgBounds.h}
          stroke={color}
          stroke-width={1.5 * scaleX}
          stroke-linecap="round"
          {opacity}
        />
      {:else if ann.annotationType === 'Strikethrough'}
        <line
          x1={svgBounds.x}
          y1={svgBounds.y + svgBounds.h / 2}
          x2={svgBounds.x + svgBounds.w}
          y2={svgBounds.y + svgBounds.h / 2}
          stroke={color}
          stroke-width={1.5 * scaleX}
          stroke-linecap="round"
          {opacity}
        />
      {:else if ann.annotationType === 'Rectangle'}
        <rect
          x={svgBounds.x}
          y={svgBounds.y}
          width={svgBounds.w}
          height={svgBounds.h}
          fill={hexToRgba(color, 0.1)}
          stroke={color}
          stroke-width={2 * scaleX}
          rx="1"
          {opacity}
        />
      {:else if ann.annotationType === 'Redaction'}
        <g>
          <rect
            x={svgBounds.x}
            y={svgBounds.y}
            width={svgBounds.w}
            height={svgBounds.h}
            fill="rgba(0, 0, 0, 0.78)"
            stroke="#111111"
            stroke-width="1.5"
            rx="1"
          />
          <line
            x1={svgBounds.x + 4}
            y1={svgBounds.y + 4}
            x2={svgBounds.x + svgBounds.w - 4}
            y2={svgBounds.y + svgBounds.h - 4}
            stroke="#ffffff"
            stroke-width="1"
            stroke-opacity="0.45"
          />
          <line
            x1={svgBounds.x + 4}
            y1={svgBounds.y + svgBounds.h - 4}
            x2={svgBounds.x + svgBounds.w - 4}
            y2={svgBounds.y + 4}
            stroke="#ffffff"
            stroke-width="1"
            stroke-opacity="0.45"
          />
        </g>
      {:else if ann.annotationType === 'Circle'}
        <ellipse
          cx={svgBounds.x + svgBounds.w / 2}
          cy={svgBounds.y + svgBounds.h / 2}
          rx={svgBounds.w / 2}
          ry={svgBounds.h / 2}
          fill={hexToRgba(color, 0.1)}
          stroke={color}
          stroke-width={2 * scaleX}
          {opacity}
        />
      {:else if ann.annotationType === 'Arrow'}
        <line
          x1={svgBounds.x}
          y1={svgBounds.y + svgBounds.h}
          x2={svgBounds.x + svgBounds.w}
          y2={svgBounds.y}
          stroke={color}
          stroke-width={2 * scaleX}
          stroke-linecap="round"
          marker-end="url(#{arrowMarkerId})"
          {opacity}
        />
      {:else if ann.annotationType === 'TextNote'}
        <g transform="translate({svgBounds.x}, {svgBounds.y})" {opacity}>
          <rect width="22" height="20" rx="4" fill={color} />
          <path d="M4 22l4-2h0" fill={color} />
          <path d="M5 7h12M5 11h8" stroke="white" stroke-width="1.5" stroke-linecap="round" />
        </g>
        {#if ann.content && isSelected}
          <foreignObject x={svgBounds.x + 28} y={svgBounds.y} width="160" height="auto">
            <div class="note-popup">
              {ann.content}
            </div>
          </foreignObject>
        {/if}
      {:else if ann.annotationType === 'Stamp'}
        <g opacity={signaturePreviewOpacity(signaturePayload, opacity)}>
          {#if signaturePayload?.kind === 'watermark'}
            <text
              x={svgBounds.x + svgBounds.w / 2}
              y={svgBounds.y + svgBounds.h / 2 + overlayFontSize * 0.3}
              fill={color}
              text-anchor="middle"
              dominant-baseline="alphabetic"
              font-size={overlayFontSize}
              style="white-space: pre; font-kerning: none"
              font-family="Arial, Helvetica, sans-serif"
              font-weight="700"
            >
              {overlayText}
            </text>
          {:else if signaturePayload?.mode === 'image'}
            <image
              href={signaturePayload.value}
              x={svgBounds.x}
              y={svgBounds.y}
              width={svgBounds.w}
              height={svgBounds.h}
              preserveAspectRatio="xMidYMid meet"
            />
          {:else if signaturePayload?.kind === 'signature' || signaturePayload?.kind === 'initials'}
            <text
              x={svgBounds.x + svgBounds.w / 2}
              y={svgBounds.y + svgBounds.h / 2 + overlayFontSize * 0.3}
              fill={color}
              text-anchor="middle"
              dominant-baseline="alphabetic"
              font-size={overlayFontSize}
              style="white-space: pre; font-kerning: none"
              font-family="'Times New Roman', Times, serif"
              font-style="italic"
            >
              {overlayText}
            </text>
          {:else}
            <rect
              x={svgBounds.x}
              y={svgBounds.y}
              width={svgBounds.w}
              height={svgBounds.h}
              fill={hexToRgba(color, 0.08)}
              stroke={color}
              stroke-width={2 * scaleX}
            />
            <text
              x={svgBounds.x + svgBounds.w / 2}
              y={svgBounds.y + svgBounds.h / 2 + overlayFontSize * 0.3}
              fill={color}
              text-anchor="middle"
              dominant-baseline="alphabetic"
              font-size={overlayFontSize}
              style="white-space: pre; font-kerning: none"
              font-family="Arial, Helvetica, sans-serif"
              font-weight="700"
            >
              {overlayText}
            </text>
          {/if}
        </g>
      {:else if ann.annotationType === 'FreehandDraw'}
        {#if ann.stroke && ann.stroke.length > 1}
          <polyline
            points={ann.stroke
              .map(
                p =>
                  `${svgBounds.x + (ann.bounds.width ? ((p.x - ann.bounds.x) / ann.bounds.width) * svgBounds.w : 0)},${svgBounds.y + (ann.bounds.height ? ((ann.bounds.y + ann.bounds.height - p.y) / ann.bounds.height) * svgBounds.h : 0)}`
              )
              .join(' ')}
            fill="none"
            stroke={color}
            stroke-width={1.5 * scaleX}
            stroke-linecap="round"
            stroke-linejoin="round"
            opacity="0.5"
          />
        {:else}
          <rect
            x={svgBounds.x}
            y={svgBounds.y}
            width={svgBounds.w}
            height={svgBounds.h}
            fill="none"
            stroke={color}
            stroke-width={1.5 * scaleX}
            stroke-dasharray="{3 * scaleX} {2 * scaleX}"
            opacity="0.5"
          />
        {/if}
      {/if}

      {#if isSelected}
        <rect
          x={svgBounds.x - 2}
          y={svgBounds.y - 2}
          width={svgBounds.w + 4}
          height={svgBounds.h + 4}
          fill="none"
          stroke="var(--color-primary-500)"
          stroke-width="1.5"
          stroke-dasharray="4 3"
          rx="2"
          pointer-events="none"
        />
        <!-- svelte-ignore a11y_no_static_element_interactions -->
        <rect
          class="annotation-resize-handle resize-handle-nw"
          x={svgBounds.x - 5}
          y={svgBounds.y - 5}
          width="10"
          height="10"
          onmousedown={e => onAnnotationPointerDown(e, ann, 'resize-nw')}
        />
        <!-- svelte-ignore a11y_no_static_element_interactions -->
        <rect
          class="annotation-resize-handle resize-handle-ne"
          x={svgBounds.x + svgBounds.w - 5}
          y={svgBounds.y - 5}
          width="10"
          height="10"
          onmousedown={e => onAnnotationPointerDown(e, ann, 'resize-ne')}
        />
        <!-- svelte-ignore a11y_no_static_element_interactions -->
        <rect
          class="annotation-resize-handle resize-handle-sw"
          x={svgBounds.x - 5}
          y={svgBounds.y + svgBounds.h - 5}
          width="10"
          height="10"
          onmousedown={e => onAnnotationPointerDown(e, ann, 'resize-sw')}
        />
        <!-- svelte-ignore a11y_no_static_element_interactions -->
        <rect
          class="annotation-resize-handle resize-handle-se"
          x={svgBounds.x + svgBounds.w - 5}
          y={svgBounds.y + svgBounds.h - 5}
          width="10"
          height="10"
          onmousedown={e => onAnnotationPointerDown(e, ann, 'resize-se')}
        />
      {/if}
    </g>
  {/each}

  {#if isDrawing && inProgressBounds}
    {@const svgBounds = boundsToSvg(inProgressBounds)}
    {@const tool = annotationToolStore.activeTool}
    {@const color = annotationToolStore.activeColor}

    {#if tool === 'redaction'}
      <rect
        x={svgBounds.x}
        y={svgBounds.y}
        width={svgBounds.w}
        height={svgBounds.h}
        fill="rgba(0, 0, 0, 0.72)"
        stroke="#111111"
        stroke-width="1.5"
        stroke-dasharray="5 3"
        pointer-events="none"
      />
    {:else if tool === 'highlight' || tool === 'underline' || tool === 'strikethrough'}
      <rect
        x={svgBounds.x}
        y={svgBounds.y}
        width={svgBounds.w}
        height={svgBounds.h}
        fill={hexToRgba(color, 0.25)}
        pointer-events="none"
      />
    {:else if tool === 'rectangle'}
      <rect
        x={svgBounds.x}
        y={svgBounds.y}
        width={svgBounds.w}
        height={svgBounds.h}
        fill={hexToRgba(color, 0.1)}
        stroke={color}
        stroke-width="2"
        stroke-dasharray="5 3"
        rx="1"
        pointer-events="none"
      />
    {:else if tool === 'circle'}
      <ellipse
        cx={svgBounds.x + svgBounds.w / 2}
        cy={svgBounds.y + svgBounds.h / 2}
        rx={Math.abs(svgBounds.w / 2)}
        ry={Math.abs(svgBounds.h / 2)}
        fill={hexToRgba(color, 0.1)}
        stroke={color}
        stroke-width="2"
        stroke-dasharray="5 3"
        pointer-events="none"
      />
    {:else if tool === 'draw' && freehandPath}
      <path
        d={freehandPath}
        fill="none"
        stroke={color}
        stroke-width="2"
        stroke-linecap="round"
        stroke-linejoin="round"
        pointer-events="none"
      />
    {:else if tool === 'arrow'}
      <line
        x1={svgBounds.x}
        y1={svgBounds.y + svgBounds.h}
        x2={svgBounds.x + svgBounds.w}
        y2={svgBounds.y}
        stroke={color}
        stroke-width="2"
        stroke-dasharray="5 3"
        stroke-linecap="round"
        pointer-events="none"
      />
    {/if}
  {/if}
</svg>

<style>
  .annotation-layer {
    position: absolute;
    top: 0;
    left: 0;
    z-index: 2;
    pointer-events: all; /* Accept mouse events */
    overflow: visible;
  }

  .annotation-layer-select-mode {
    pointer-events: none;
  }

  :global(.annotation-shape) {
    cursor: pointer;
    pointer-events: auto;
  }

  :global(.annotation-selected-shape) {
    cursor: move;
  }

  :global(.annotation-resize-handle) {
    fill: var(--surface-panel);
    pointer-events: auto;
    stroke: var(--color-primary-500);
    stroke-width: 1.5;
  }

  :global(.resize-handle-nw),
  :global(.resize-handle-se) {
    cursor: nwse-resize;
  }

  :global(.resize-handle-ne),
  :global(.resize-handle-sw) {
    cursor: nesw-resize;
  }

  :global(.annotation-shape:hover rect),
  :global(.annotation-shape:hover ellipse),
  :global(.annotation-shape:hover line),
  :global(.annotation-shape:hover path) {
    filter: brightness(0.9);
  }

  :global(.note-popup) {
    background: white;
    border: 1px solid var(--border-default);
    border-radius: 4px;
    padding: 4px 6px;
    font-size: 11px;
    color: #333;
    box-shadow: 0 2px 8px rgba(0, 0, 0, 0.15);
    max-width: 160px;
    word-wrap: break-word;
  }
</style>
