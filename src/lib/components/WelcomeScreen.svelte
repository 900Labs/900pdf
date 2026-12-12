<!--
  WelcomeScreen.svelte — Welcome/empty state screen for 900PDF.

  Displayed in the main viewer area when no document is open. Provides:
    - Application name and logo mark
    - Primary "Open File" call-to-action button
    - Drag-and-drop hint
    - Recent files list (fetched from the backend)
    - Keyboard shortcut reference

  Design philosophy:
    Clean, centered layout with generous whitespace. The welcome screen should
    feel calm and inviting — not feature-showcasing. The most important action
    (opening a file) is prominent; recent files are secondary.

  Props:
    - onOpenFile: () => void — Called when the user clicks "Open File"
    - onOpenPath: (path: string) => void — Called when a recent file is clicked
-->

<script lang="ts">
  import { onMount } from 'svelte'
  import { t } from '$lib/i18n/index.js'
  import { documentStore } from '$lib/stores/app.js'
  import { formatDate, formatFileSize } from '$lib/utils/format/formatting.js'
  import { formatShortcut } from '$lib/utils/format/keyboard.js'

  // ── Props ───────────────────────────────────────────────────────────────────
  interface Props {
    /** Called when the user clicks the "Open File" button. */
    onOpenFile: () => void
    /** Called when the user clicks a recent file entry. */
    onOpenPath: (path: string) => void
  }

  const { onOpenFile, onOpenPath }: Props = $props()

  // ── Keyboard shortcut display strings ──────────────────────────────────────
  const shortcutOpen = formatShortcut('O', ['ctrl'])
  const shortcutSearch = formatShortcut('F', ['ctrl'])
  const shortcutZoomIn = formatShortcut('+', ['ctrl'])
  const shortcutZoomOut = formatShortcut('-', ['ctrl'])

  // ── Load recent files on mount ──────────────────────────────────────────────
  onMount(async () => {
    try {
      await documentStore.loadRecentFiles()
    } catch (err) {
      console.error('[WelcomeScreen] Failed to load recent files:', err)
    }
  })
</script>

<div class="welcome-screen" role="main" aria-label={t('welcome.title')}>
  <!-- ── Logo and headline ─────────────────────────────────────────────────── -->
  <div class="welcome-hero">
    <!-- SVG logo mark: stylized document with a fold corner and teal accent -->
    <svg
      class="welcome-logo"
      viewBox="0 0 64 64"
      fill="none"
      xmlns="http://www.w3.org/2000/svg"
      aria-hidden="true"
      role="img"
    >
      <!-- Document body -->
      <path
        d="M12 6C12 4.895 12.895 4 14 4H40L52 16V58C52 59.105 51.105 60 50 60H14C12.895 60 12 59.105 12 58V6Z"
        fill="var(--surface-panel)"
        stroke="var(--border-strong)"
        stroke-width="2"
      />
      <!-- Folded corner -->
      <path d="M40 4L52 16H42C40.895 16 40 15.105 40 14V4Z" fill="var(--border-strong)" />
      <!-- Teal accent bar -->
      <rect x="20" y="26" width="24" height="3" rx="1.5" fill="var(--color-primary-500)" />
      <rect x="20" y="34" width="18" height="3" rx="1.5" fill="var(--color-primary-300)" />
      <rect x="20" y="42" width="21" height="3" rx="1.5" fill="var(--color-primary-200)" />
    </svg>

    <h1 class="welcome-app-name">900PDF</h1>
    <p class="welcome-tagline">{t('welcome.headline')}</p>
    <p class="welcome-mission">{t('welcome.mission')}</p>
  </div>

  <!-- ── Primary action ────────────────────────────────────────────────────── -->
  <div class="welcome-actions">
    <button
      class="welcome-open-btn toolbar-btn primary"
      onclick={onOpenFile}
      aria-label="{t('welcome.openCta')} (keyboard shortcut: {shortcutOpen})"
    >
      <!-- Open file icon -->
      <svg width="16" height="16" viewBox="0 0 16 16" fill="none" aria-hidden="true">
        <path
          d="M2 4.5A1.5 1.5 0 013.5 3h3.086a1.5 1.5 0 011.06.44L8.94 4.56A1.5 1.5 0 0010 5H12.5A1.5 1.5 0 0114 6.5v6a1.5 1.5 0 01-1.5 1.5h-9A1.5 1.5 0 012 12.5V4.5z"
          stroke="currentColor"
          stroke-width="1.5"
          stroke-linecap="round"
          stroke-linejoin="round"
        />
      </svg>
      {t('welcome.openCta')}
    </button>

    <p class="welcome-drag-hint" aria-hidden="true">
      {t('welcome.dragHint')}
    </p>
  </div>

  <!-- ── Recent files ───────────────────────────────────────────────────────── -->
  <div class="welcome-recent">
    <h2 class="welcome-section-title">{t('welcome.recentFiles')}</h2>

    {#if documentStore.recentFiles.length === 0}
      <p class="welcome-empty-state">{t('welcome.noRecent')}</p>
    {:else}
      <ul class="recent-files-list" role="list">
        {#each documentStore.recentFiles as file (file.path)}
          <li>
            <button
              class="recent-file-item"
              onclick={() => onOpenPath(file.path)}
              aria-label={t('welcome.openFileItem', { title: file.title })}
              title={file.path}
            >
              <!-- PDF document icon -->
              <svg
                class="recent-file-icon"
                width="28"
                height="32"
                viewBox="0 0 28 32"
                fill="none"
                aria-hidden="true"
              >
                <path
                  d="M2 3C2 1.895 2.895 1 4 1H19L26 8V29C26 30.105 25.105 31 24 31H4C2.895 31 2 30.105 2 29V3Z"
                  fill="var(--surface-hover)"
                  stroke="var(--border-default)"
                  stroke-width="1"
                />
                <path d="M19 1L26 8H21C19.895 8 19 7.105 19 6V1Z" fill="var(--border-default)" />
                <text
                  x="14"
                  y="23"
                  text-anchor="middle"
                  font-size="7"
                  font-weight="600"
                  fill="var(--color-primary-500)"
                  font-family="sans-serif">PDF</text
                >
              </svg>

              <div class="recent-file-info">
                <span class="recent-file-title">{file.title}</span>
                <span class="recent-file-meta">
                  {t('welcome.pageCount', { count: file.pageCount })}
                  &middot;
                  {formatDate(file.lastOpened)}
                </span>
              </div>

              <!-- Chevron indicator -->
              <svg
                class="recent-file-chevron"
                width="14"
                height="14"
                viewBox="0 0 14 14"
                fill="none"
                aria-hidden="true"
              >
                <path
                  d="M5 3l4 4-4 4"
                  stroke="currentColor"
                  stroke-width="1.5"
                  stroke-linecap="round"
                  stroke-linejoin="round"
                />
              </svg>
            </button>
          </li>
        {/each}
      </ul>
    {/if}
  </div>

  <!-- ── Keyboard shortcut hints ───────────────────────────────────────────── -->
  <div class="welcome-shortcuts" aria-label={t('welcome.shortcutsHint')}>
    <h2 class="welcome-section-title">{t('welcome.shortcutsHint')}</h2>
    <dl class="shortcuts-grid">
      <div class="shortcut-row">
        <dt><kbd>{shortcutOpen}</kbd></dt>
        <dd>{t('welcome.openCta')}</dd>
      </div>
      <div class="shortcut-row">
        <dt><kbd>{shortcutSearch}</kbd></dt>
        <dd>{t('toolbar.searchToggle')}</dd>
      </div>
      <div class="shortcut-row">
        <dt><kbd>{shortcutZoomIn}</kbd> / <kbd>{shortcutZoomOut}</kbd></dt>
        <dd>{t('toolbar.zoomIn')} / {t('toolbar.zoomOut')}</dd>
      </div>
      <div class="shortcut-row">
        <dt><kbd>←</kbd> / <kbd>→</kbd></dt>
        <dd>{t('toolbar.previousPage')} / {t('toolbar.nextPage')}</dd>
      </div>
      <div class="shortcut-row">
        <dt><kbd>Ctrl+S</kbd></dt>
        <dd>{t('toolbar.save')}</dd>
      </div>
    </dl>
  </div>
</div>

<style>
  /* ── Welcome screen layout ──────────────────────────────────────────────── */

  .welcome-screen {
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: flex-start;
    width: 100%;
    height: 100%;
    overflow-y: auto;
    padding: var(--space-32) var(--space-16) var(--space-24);
    gap: var(--space-16);
    background-color: var(--surface-viewer);
    user-select: none;
    -webkit-user-select: none;
  }

  /* ── Hero section ───────────────────────────────────────────────────────── */

  .welcome-hero {
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: var(--space-4);
    text-align: center;
  }

  .welcome-logo {
    width: 64px;
    height: 64px;
    filter: drop-shadow(0 4px 8px rgba(0, 0, 0, 0.12));
  }

  .welcome-app-name {
    font-size: var(--text-2xl);
    font-weight: var(--weight-semibold);
    color: var(--text-primary);
    letter-spacing: var(--tracking-tight);
    line-height: var(--leading-tight);
    margin: 0;
  }

  .welcome-tagline {
    font-size: var(--text-md);
    color: var(--text-secondary);
    line-height: var(--leading-snug);
    max-width: 320px;
  }

  .welcome-mission {
    font-size: var(--text-sm);
    color: var(--text-muted);
    line-height: var(--leading-normal);
    max-width: 420px;
    margin-block-start: var(--space-xs);
    text-align: center;
  }

  /* ── Actions ────────────────────────────────────────────────────────────── */

  .welcome-actions {
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: var(--space-6);
  }

  .welcome-open-btn {
    height: 40px;
    padding: 0 var(--space-10);
    font-size: var(--text-md);
    font-weight: var(--weight-semibold);
    gap: var(--space-3);
    border-radius: var(--border-radius-md);
  }

  .welcome-drag-hint {
    font-size: var(--text-sm);
    color: var(--text-tertiary);
  }

  /* ── Section titles ─────────────────────────────────────────────────────── */

  .welcome-section-title {
    font-size: var(--text-xs);
    font-weight: var(--weight-semibold);
    color: var(--text-tertiary);
    text-transform: uppercase;
    letter-spacing: var(--tracking-wider);
    margin-bottom: var(--space-4);
  }

  /* ── Recent files ───────────────────────────────────────────────────────── */

  .welcome-recent {
    width: 100%;
    max-width: 480px;
  }

  .welcome-empty-state {
    font-size: var(--text-sm);
    color: var(--text-tertiary);
    text-align: center;
    padding: var(--space-8);
  }

  .recent-files-list {
    display: flex;
    flex-direction: column;
    gap: var(--space-1);
  }

  .recent-file-item {
    display: flex;
    align-items: center;
    gap: var(--space-4);
    padding: var(--space-4) var(--space-4);
    border-radius: var(--border-radius-md);
    background-color: transparent;
    cursor: pointer;
    width: 100%;
    text-align: left;
    transition: background-color var(--duration-fast) var(--ease-out);
  }

  .recent-file-item:hover {
    background-color: var(--surface-hover);
  }

  .recent-file-item:focus-visible {
    outline: 2px solid var(--border-focus);
    outline-offset: 1px;
  }

  .recent-file-icon {
    flex-shrink: 0;
    opacity: 0.7;
  }

  .recent-file-info {
    display: flex;
    flex-direction: column;
    gap: var(--space-1);
    min-width: 0;
    flex: 1;
  }

  .recent-file-title {
    font-size: var(--text-sm);
    font-weight: var(--weight-medium);
    color: var(--text-primary);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .recent-file-meta {
    font-size: var(--text-xs);
    color: var(--text-tertiary);
  }

  .recent-file-chevron {
    flex-shrink: 0;
    color: var(--icon-muted);
    opacity: 0;
    transition: opacity var(--duration-fast) var(--ease-out);
  }

  .recent-file-item:hover .recent-file-chevron {
    opacity: 1;
  }

  /* ── Keyboard shortcuts ─────────────────────────────────────────────────── */

  .welcome-shortcuts {
    width: 100%;
    max-width: 480px;
  }

  .shortcuts-grid {
    display: grid;
    grid-template-columns: auto 1fr;
    gap: var(--space-2) var(--space-8);
  }

  .shortcut-row {
    display: contents;
  }

  .shortcut-row dt {
    display: flex;
    align-items: center;
    gap: var(--space-2);
    justify-content: flex-end;
  }

  .shortcut-row dd {
    font-size: var(--text-sm);
    color: var(--text-secondary);
    display: flex;
    align-items: center;
  }

  kbd {
    display: inline-flex;
    align-items: center;
    padding: var(--space-1) var(--space-3);
    background-color: var(--surface-panel);
    border: 1px solid var(--border-strong);
    border-bottom-width: 2px;
    border-radius: var(--border-radius-sm);
    font-family: var(--font-mono);
    font-size: var(--text-xs);
    color: var(--text-secondary);
    white-space: nowrap;
  }
</style>
