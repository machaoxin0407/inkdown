<script lang="ts">
  import { onDestroy } from 'svelte';
  import { indexState, refreshIndex } from './lib/workspace';
  import { basename } from './lib/types';
  import { api, desktop } from './lib/api';
  import type { Tab } from './lib/types';
  import { sourceVersion, dirty } from './lib/types';
  import type { SearchHit } from './lib/workspace';
  export let workspace: string;
  export let tabs: Tab[];
  export let revision = 0;
  export let beforeSearch: () => void = () => {};
  export let onopen: (hit: SearchHit) => void;
  export let query = '';
  export let composing = false;
  export let onpath: (path: string, id?: string) => void;
  let sensitive = false,
    loading = false,
    message = '';
  let hits: SearchHit[] = [],
    token = 0;
  let timer: ReturnType<typeof setTimeout>;
  function schedule() {
    clearTimeout(timer);
    const id = ++token;
    hits = [];
    message = '';
    if (desktop) void api.cancelSearch();
    if (!query || !workspace) {
      hits = [];
      loading = false;
      return;
    }
    if (composing) return;
    void refreshIndex();
    loading = true;
    timer = setTimeout(async () => {
      try {
        beforeSearch();
        const result = await api.search(
          workspace,
          query,
          sensitive,
          tabs
            .filter((t) => t.path && dirty(t))
            .map((t) => ({ path: t.path, content: t.content, sourceVersion: sourceVersion(t) })),
        );
        if (id !== token) return;
        if (!result.cancelled) hits = result.hits;
        message = `${result.truncated ? '仅显示前 500 个正文匹配，请缩小搜索范围。' : ''}${result.skipped ? `跳过 ${result.skipped} 个无法读取的文件。` : ''}`;
      } catch (e) {
        if (id === token) message = String(e);
      } finally {
        if (id === token) loading = false;
      }
    }, 250);
  }
  $: {
    workspace;
    revision;
    query;
    sensitive;
    composing;
    schedule();
  }
  $: titleHits =
    !query || composing
      ? []
      : [
          ...tabs.filter((t) => !t.path || !workspace),
          ...$indexState.paths.map((path) => ({ path, name: basename(path), id: undefined })),
        ]
          .filter((t) =>
            sensitive ? t.name.includes(query) : t.name.toLowerCase().includes(query.toLowerCase()),
          )
          .slice(0, 50);
  onDestroy(() => {
    token++;
    clearTimeout(timer);
    if (desktop) void api.cancelSearch();
  });
</script>

<section class="workspace-search" aria-label="搜索工作区">
  {#each titleHits as item}
    <button class="note-result" on:click={() => onpath(item.path, item.id)}
      ><strong>{item.name}</strong><small>{item.path.replace(workspace, '') || '未保存'}</small
      ></button
    >
  {/each}
  <label><input type="checkbox" bind:checked={sensitive} />区分大小写</label>
  <p role="status">
    {!workspace ? '请先打开文件夹' : loading ? '正在搜索…' : `${hits.length} 个正文匹配`}
  </p>
  {#if message}<p role="status">{message}</p>{/if}
  {#each hits as hit}<button class="workspace-hit" on:click={() => onopen(hit)}
      ><strong>{hit.path.replace(workspace, '').replace(/^[\\/]/, '')}:{hit.line}</strong><span
        >{hit.snippet}</span
      ></button
    >{/each}
</section>
