// @vitest-environment happy-dom
import { describe, expect, it, vi } from 'vitest'
import { mount, unmount } from 'svelte'
import FormClosePrompt from './FormClosePrompt.svelte'

vi.mock('$lib/i18n/index.js', () => ({ t: (key: string) => key }))

describe('form close warning', () => {
  it.each([true, false])(
    'uses the closing document protection state: %s',
    async protectedSource => {
      const component = mount(FormClosePrompt, {
        target: document.body,
        props: {
          fileName: 'form.pdf',
          protectedSource,
          error: null,
          saving: false,
          onCancel: vi.fn(),
          onDiscard: vi.fn(),
          onSave: vi.fn(),
        },
      })
      const dialog = document.querySelector('[role=dialog]')!
      const warning = dialog.querySelector('#form-close-signed-warning')
      expect(Boolean(warning)).toBe(protectedSource)
      if (protectedSource) {
        expect(warning?.textContent).toBe('signedCopy.warning')
        expect(dialog.getAttribute('aria-describedby')).toContain('form-close-signed-warning')
      }
      await unmount(component)
    }
  )
})
