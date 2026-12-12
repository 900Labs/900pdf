<script lang="ts">
  import { overlayStyle } from './overlay-geometry.js'
  import type { PageTextLayer, TextBounds } from '$lib/api/pdf/index.js'

  interface Props {
    pageIndex: number
    pageWidth: number
    pageHeight: number
    pdfWidth: number
    pdfHeight: number
    textLayer: PageTextLayer | null
    interactive?: boolean
  }

  const {
    pageIndex,
    pageWidth,
    pageHeight,
    pdfWidth,
    pdfHeight,
    textLayer,
    interactive = false,
  }: Props = $props()

  const scaleX = $derived(pageWidth / pdfWidth)
  const scaleY = $derived(pageHeight / pdfHeight)

  function boundsToCss(bounds: TextBounds): string {
    const left = bounds.x * scaleX
    const top = pageHeight - (bounds.y + bounds.height) * scaleY
    const width = Math.max(1, bounds.width * scaleX)
    const height = Math.max(1, bounds.height * scaleY)
    return overlayStyle(left, top, width, height, textLayer?.rotation, true)
  }
</script>

{#if textLayer}
  <div
    class="text-layer"
    class:text-layer-interactive={interactive}
    aria-hidden="true"
    data-page-index={pageIndex}
  >
    {#each textLayer.spans as span, index (`${pageIndex}-${index}`)}
      <span class="text-span" style={boundsToCss(span.bounds)}>{span.text}</span>
    {/each}
  </div>
{/if}

<style>
  .text-layer {
    position: absolute;
    inset: 0;
    z-index: 1;
    overflow: hidden;
    pointer-events: none;
    user-select: text;
    -webkit-user-select: text;
  }

  .text-layer-interactive {
    pointer-events: none;
  }

  .text-span {
    position: absolute;
    display: block;
    color: transparent;
    line-height: 1;
    white-space: pre;
    transform-origin: center;
    user-select: text;
    -webkit-user-select: text;
    pointer-events: none;
  }

  .text-layer-interactive .text-span {
    pointer-events: auto;
  }

  .text-span::selection {
    background: rgba(47, 111, 237, 0.28);
    color: transparent;
  }
</style>
