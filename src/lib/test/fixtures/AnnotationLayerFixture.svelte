<script lang="ts">
  interface Props {
    pageIndex: number
    annotations: unknown[]
  }

  const { pageIndex, annotations }: Props = $props()
</script>

<div
  data-testid="annotation-layer"
  data-page-index={pageIndex}
  data-annotation-count={annotations.length}
></div>
