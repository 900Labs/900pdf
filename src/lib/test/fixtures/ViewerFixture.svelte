<script lang="ts">
  interface Props {
    onDropFile: (path: string) => void
  }

  const { onDropFile }: Props = $props()
</script>

<div data-testid="viewer-fixture" data-on-drop={typeof onDropFile}>Viewer</div>
