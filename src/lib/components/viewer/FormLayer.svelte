<script lang="ts">
  import { overlayStyle } from './overlay-geometry.js'
  import { formStore } from '$lib/stores/app.js'
  import type { PdfFormField, PdfFormFieldWidget } from '$lib/api/pdf/index.js'

  interface Props {
    pageIndex: number
    pageWidth: number
    pageHeight: number
    pdfWidth: number
    pdfHeight: number
    printOnly?: boolean
    readOnly?: boolean
  }

  const {
    pageIndex,
    pageWidth,
    pageHeight,
    pdfWidth,
    pdfHeight,
    printOnly = false,
    readOnly = false,
  }: Props = $props()

  const pageFields = $derived(formStore.fieldsByPage.get(pageIndex) ?? [])

  function widgetsForPage(field: PdfFormField): PdfFormFieldWidget[] {
    return field.widgets.filter(widget => widget.pageIndex === pageIndex)
  }

  function widgetBounds(widget: PdfFormFieldWidget) {
    const left = (widget.rect.left / pdfWidth) * pageWidth
    const top = ((pdfHeight - widget.rect.top) / pdfHeight) * pageHeight
    const width = ((widget.rect.right - widget.rect.left) / pdfWidth) * pageWidth
    const height = ((widget.rect.top - widget.rect.bottom) / pdfHeight) * pageHeight
    return { left, top, width, height }
  }

  function isDateLikeField(field: PdfFormField): boolean {
    return /\b(date|dob|birth)\b/i.test(`${field.name} ${field.label}`)
  }

  function printValue(field: PdfFormField, value: string): string {
    if (field.fieldType === 'choice') {
      return field.options.find(option => option.value === value)?.label ?? value
    }
    return value
  }

  function printValueStyle(
    value: string,
    multiline: boolean,
    width: number,
    height: number
  ): string {
    const inlinePadding = Math.min(3, width * 0.06)
    const blockPadding = Math.min(1, height * 0.06)
    const availableWidth = Math.max(0, width - 2 * inlinePadding)
    const availableHeight = Math.max(0, height - 2 * blockPadding)
    let fontSize = Math.min(11, availableHeight / 1.2)

    // The print layer is hidden until print media is active, so measure using
    // a separate element in the same document before handing off to the OS.
    if (value && availableWidth > 0 && fontSize > 0 && typeof document !== 'undefined') {
      const probe = document.createElement('span')
      probe.textContent = value
      Object.assign(probe.style, {
        position: 'fixed',
        left: '-10000px',
        top: '0',
        visibility: 'hidden',
        width: multiline ? `${availableWidth}px` : 'max-content',
        whiteSpace: multiline ? 'pre-wrap' : 'pre',
        overflowWrap: multiline ? 'anywhere' : 'normal',
        lineHeight: '1.2',
        fontSize: `${fontSize}px`,
      })
      document.body.appendChild(probe)
      try {
        // Glyph advances can change nonlinearly at small sizes on desktop
        // system fonts. Measure the fit instead of scaling by a width ratio.
        const fits = () => {
          const measured = probe.getBoundingClientRect()
          return (
            measured.width <= availableWidth + 0.01 && measured.height <= availableHeight + 0.01
          )
        }
        if (!fits()) {
          let min = 0
          let max = fontSize
          for (let step = 0; step < 8; step += 1) {
            const candidate = (min + max) / 2
            probe.style.fontSize = `${candidate}px`
            if (fits()) min = candidate
            else max = candidate
          }
          fontSize = min
        }
      } finally {
        probe.remove()
      }
    }

    return `font-size:${fontSize}px;padding:${blockPadding}px ${inlinePadding}px;`
  }
</script>

{#if pageFields.length > 0}
  <div class="form-layer" aria-label="PDF form fields">
    {#each pageFields as field (field.name)}
      {#each widgetsForPage(field) as widget, widgetIndex (`${field.name}-${widgetIndex}`)}
        {@const value = formStore.valueFor(field.name)}
        {@const { left, top, width, height } = widgetBounds(widget)}
        {@const style = overlayStyle(left, top, width, height, widget.rotation)}
        {@const checked =
          field.fieldType === 'checkbox'
            ? value === 'true'
            : widget.exportValue !== null && value === widget.exportValue}
        {#if printOnly}
          <div class="form-widget form-widget-print" {style} aria-label={field.label}>
            {#if field.fieldType === 'checkbox' || field.fieldType === 'radio'}
              <span
                class="form-print-mark"
                class:radio={field.fieldType === 'radio'}
                class:checked
                aria-hidden="true"
              ></span>
            {:else}
              {@const text = printValue(field, value)}
              {@const sideways = widget.rotation === 90 || widget.rotation === 270}
              <span
                class="form-print-value"
                class:multiline={field.multiline}
                style={printValueStyle(
                  text,
                  field.multiline,
                  sideways ? height : width,
                  sideways ? width : height
                )}>{text}</span
              >
            {/if}
          </div>
        {:else}
          {@const disabled = readOnly || field.readOnly}
          <label class="form-widget" {style}>
            <span class="sr-only">{field.label}</span>
            {#if field.fieldType === 'text'}
              {#if field.multiline}
                <textarea
                  class="form-control form-control-text"
                  {value}
                  {disabled}
                  maxlength={field.maxLength ?? undefined}
                  aria-invalid={formStore.errorFor(field.name) !== null}
                  oninput={event =>
                    formStore.setValue(field.name, (event.target as HTMLTextAreaElement).value)}
                ></textarea>
              {:else}
                <input
                  class="form-control form-control-text"
                  type={isDateLikeField(field) &&
                  (!field.value || /^\d{4}-\d{2}-\d{2}$/.test(field.value))
                    ? 'date'
                    : 'text'}
                  {value}
                  {disabled}
                  maxlength={field.maxLength ?? undefined}
                  aria-invalid={formStore.errorFor(field.name) !== null}
                  oninput={event =>
                    formStore.setValue(field.name, (event.target as HTMLInputElement).value)}
                />
              {/if}
            {:else if field.fieldType === 'checkbox'}
              <input
                class="form-control form-control-check"
                type="checkbox"
                {checked}
                {disabled}
                aria-invalid={formStore.errorFor(field.name) !== null}
                onchange={event =>
                  formStore.setValue(
                    field.name,
                    (event.target as HTMLInputElement).checked ? 'true' : 'false'
                  )}
              />
            {:else if field.fieldType === 'radio'}
              <input
                class="form-control form-control-check"
                class:form-control-invalid={formStore.errorFor(field.name) !== null}
                type="radio"
                name={field.name}
                value={widget.exportValue ?? ''}
                {checked}
                {disabled}
                onchange={event =>
                  formStore.setValue(field.name, (event.target as HTMLInputElement).value)}
              />
            {:else if field.fieldType === 'choice'}
              <select
                class="form-control form-control-select"
                {value}
                {disabled}
                aria-invalid={formStore.errorFor(field.name) !== null}
                onchange={event =>
                  formStore.setValue(field.name, (event.target as HTMLSelectElement).value)}
              >
                <option value=""></option>
                {#if value && !field.options.some(option => option.value === value)}
                  <option {value}>{value}</option>
                {/if}
                {#each field.options as option (option.value)}
                  <option value={option.value}>{option.label}</option>
                {/each}
              </select>
            {/if}
          </label>
        {/if}
      {/each}
    {/each}
  </div>
{/if}

<style>
  .form-layer {
    position: absolute;
    inset: 0;
    z-index: 14;
    pointer-events: none;
  }

  .form-widget {
    position: absolute;
    display: block;
    background: #fff;
    pointer-events: auto;
  }

  /* Keep the accessible name out of the PDF's fixed widget rectangle. */
  .sr-only {
    position: absolute;
    width: 1px;
    height: 1px;
    overflow: hidden;
    clip-path: inset(50%);
    white-space: nowrap;
  }

  .form-control {
    display: block;
    width: 100%;
    height: 100%;
    min-width: 14px;
    min-height: 14px;
    border: 1px solid rgba(43, 109, 217, 0.72);
    border-radius: 3px;
    background: #fff;
    color: #111;
    color-scheme: light;
    font: inherit;
    font-size: 11px;
    outline: none;
  }

  .form-control:focus {
    border-color: var(--color-primary-600);
    box-shadow: 0 0 0 2px rgba(43, 109, 217, 0.24);
  }

  .form-control[aria-invalid='true'],
  .form-control-invalid {
    border-color: var(--color-danger-500);
  }

  .form-control-text {
    padding: 2px 4px;
    resize: none;
  }

  .form-control-check {
    accent-color: var(--color-primary-600);
  }

  .form-control-select {
    padding-inline: 3px;
  }

  .form-widget-print {
    display: flex;
    align-items: center;
    overflow: hidden;
    background: transparent;
    color: #000;
    font-size: 11px;
    pointer-events: none;
    -webkit-print-color-adjust: exact;
    print-color-adjust: exact;
  }

  .form-print-value {
    line-height: 1.2;
    white-space: pre;
  }

  .form-print-value.multiline {
    align-self: flex-start;
    min-width: 0;
    width: 100%;
    white-space: pre-wrap;
    overflow-wrap: anywhere;
  }

  .form-print-mark {
    display: grid;
    place-items: center;
    width: min(85%, 12px);
    max-height: 85%;
    aspect-ratio: 1;
    margin: auto;
    border: 1px solid currentColor;
    border-radius: 2px;
  }

  .form-print-mark.radio {
    border-radius: 50%;
  }

  .form-print-mark.checked::after {
    content: '';
    width: 52%;
    height: 30%;
    border: solid currentColor;
    border-width: 0 0 2px 2px;
    transform: translateY(-12%) rotate(-45deg);
  }

  .form-print-mark.radio.checked::after {
    width: 0;
    height: 0;
    border: 3px solid currentColor;
    border-radius: 50%;
    transform: none;
  }
</style>
