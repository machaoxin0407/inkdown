<script lang="ts">
  import { Minus, Plus, Check } from 'lucide-svelte';
  import { normalizeZoom, MIN_ZOOM, MAX_ZOOM } from './lib/zoom';
  import type { Tab } from './lib/types';
  import { progressPercent } from './lib/shell';
  export let active: Pick<Tab, 'bom' | 'newline' | 'position'> | undefined;
  export let characterCount: number;
  export let unsaved: boolean;
  export let busy: boolean;
  export let zoom: number;
  $: progress = progressPercent(active?.position?.progress);
</script>

<footer class="statusbar">
  {#if active}<div class="reading-track" aria-hidden="true">
      <i style:width={progress + '%'}></i>
    </div>{/if}
  <div class="zoom-controls" role="group" aria-label="文档缩放">
    <button
      aria-label="缩小文档"
      title="缩小 Ctrl+-"
      disabled={busy || zoom <= MIN_ZOOM}
      on:click={() => (zoom = normalizeZoom(zoom - 10))}><Minus size={14} /></button
    >
    <button
      class="zoom-reset"
      aria-label={`当前缩放 ${zoom}%，点击恢复 100%`}
      title="恢复 100% Ctrl+0"
      disabled={busy}
      on:click={() => (zoom = 100)}>{zoom}%</button
    >
    <button
      aria-label="放大文档"
      title="放大 Ctrl++"
      disabled={busy || zoom >= MAX_ZOOM}
      on:click={() => (zoom = normalizeZoom(zoom + 10))}><Plus size={14} /></button
    >
  </div>

  <span
    >{#if busy}<span class="status-dot pending"></span>正在处理…{:else}{#if unsaved}<span
          class="dirty-dot"
        ></span>有未保存的修改{:else}<Check size={13} />一切就绪{/if}{/if}</span
  >
  <div>
    {#if active}<span>{characterCount.toLocaleString()} 字符 · {progress}%</span><span
        >UTF-8{active.bom ? ' BOM' : ''}</span
      ><span>{active.newline}</span><span>Markdown</span>{/if}
  </div>
</footer>
