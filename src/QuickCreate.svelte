<script lang="ts">
  import { onMount } from 'svelte';
  export let kind: string;
  export let name = '';
  export let location = '';
  export let template = false;
  export let busy = false;
  export let error = '';
  export let oncreate: () => void;
  export let oncancel: () => void;
  let input: HTMLInputElement;
  $: label =
    kind === 'note'
      ? '笔记'
      : kind === 'chapter'
        ? '章节'
        : kind === 'file'
          ? '文档'
          : kind === 'folder'
            ? '文件夹'
            : '笔记本';
  onMount(() => {
    input.focus();
    input.scrollIntoView({ block: 'nearest' });
  });
</script>

<form
  class="notebook-quick-create"
  aria-label={`快速新建${label}`}
  on:submit|preventDefault={oncreate}
>
  <label for="notebook-quick-name">{template ? '新建知识点笔记' : `新建${label}`}</label>
  <div class="name-entry">
    <input
      id="notebook-quick-name"
      bind:this={input}
      bind:value={name}
      aria-label={`${label}名称`}
      maxlength="100"
      placeholder={`输入名称，Enter 创建`}
      disabled={busy}
      on:keydown={(e) => {
        if (e.isComposing) {
          if (e.key !== 'Enter') return;
          e.preventDefault();
          e.stopPropagation();
        }
        if (e.key === 'Escape') {
          e.stopPropagation();
          if (!busy) oncancel();
        }
      }}
    />
    <button type="submit" class="nav-icon" aria-label="创建" title="创建" disabled={busy}>↵</button>
    <button
      type="button"
      class="nav-icon"
      aria-label="取消"
      title="取消"
      disabled={busy}
      on:click={oncancel}>×</button
    >
  </div>
  <small>{location || '笔记库'} · {busy ? '创建中…' : '留空使用默认名称'}</small>
  {#if error}<p role="alert">{error}</p>{/if}
</form>
