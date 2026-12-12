<!--
  +layout.svelte — Root SvelteKit layout component for 900PDF.

  This is the outermost component wrapper that SvelteKit renders for every
  route in the application. Because 900PDF is a single-page Tauri app with
  one route, this layout is minimal:

    1. Imports the global stylesheet (app.css) — this is the only place
       it needs to be imported; SvelteKit propagates it to every child.
    2. Renders the route-level {#snippet children /} (Svelte 5 syntax),
       which in practice is always +page.svelte.
    3. Renders the global Toast notification overlay so toasts can appear
       from any component in the tree.

  Architecture note:
    We deliberately keep this file lean. All application state and logic lives
    in the $lib/stores/ layer, not in layouts or pages.
-->

<script lang="ts">
  import '../app.css'
  import { t } from '$lib/i18n/index.js'
  import { ensureDefaultToastStore } from '$lib/stores/ui/index.js'
  import type { Snippet } from 'svelte'

  interface Props {
    /** The page content injected by SvelteKit's routing. */
    children: Snippet
  }

  const { children }: Props = $props()
  const toastStore = ensureDefaultToastStore()
</script>

<!-- Route content -->
{@render children()}

<!-- ── Global toast overlay ──────────────────────────────────────────────── -->
{#if toastStore.toasts.length > 0}
  <div
    class="toast-container"
    role="status"
    aria-live="polite"
    aria-label={t('accessibility.notifications')}
  >
    {#each toastStore.toasts as toast (toast.id)}
      <div class="toast {toast.type}" role="alert" aria-atomic="true">
        <span class="toast-message">{toast.message}</span>
        <button
          class="icon-btn"
          onclick={() => toastStore.dismissToast(toast.id)}
          aria-label={t('accessibility.dismissNotification')}
          style="margin-left: auto; width: 20px; height: 20px;"
        >
          ×
        </button>
      </div>
    {/each}
  </div>
{/if}
