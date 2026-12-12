<script lang="ts">
  interface Props {
    onOpenFile: () => void | Promise<void>
    onSaveFile: () => void | Promise<void>
  }

  const { onOpenFile, onSaveFile }: Props = $props()
</script>

<div data-testid="toolbar-fixture">
  <button type="button" data-testid="open-file" onclick={() => void onOpenFile()}> Open </button>
  <button type="button" data-testid="save-file" onclick={() => void onSaveFile()}> Save </button>
</div>
