<script lang="ts">
  import { Plus, Search, X } from 'lucide-svelte';
  export let id: string;
  export let label: string;
  export let placeholder: string;
  export let createLabel: string;
  export let location = '';
  export let query = '';
  export let composing = false;
  export let disabled = false;
  export let oncreate: () => void;
  export let onsearch: () => void;
</script>

<div class="directory-tools">
  <div class="directory-search">
    <Search size={15} />
    <input
      {id}
      aria-label={label}
      {placeholder}
      bind:value={query}
      on:compositionstart={() => (composing = true)}
      on:compositionend={() => (composing = false)}
      on:input={onsearch}
      on:keydown={(event) => {
        if (event.key === 'Escape' && !event.isComposing && query) {
          event.stopPropagation();
          query = '';
        }
      }}
    />
    {#if query}<button
        aria-label="清空搜索"
        on:click={() => {
          query = '';
          document.getElementById(id)?.focus();
        }}><X size={14} /></button
      >{/if}
  </div>
  <button
    class="primary"
    aria-label={createLabel}
    title={location ? `新建到 ${location}` : '新建 Ctrl+N'}
    {disabled}
    on:click={oncreate}><Plus size={16} />新建</button
  >
</div>
