<script lang="ts">
  import { onMount, tick } from 'svelte';
  import QuickCreate from './QuickCreate.svelte';
  import {
    BookOpen,
    Plus,
    ChevronDown,
    History,
    ArrowLeft,
    Book,
    Folder,
    ChevronRight,
    FileText,
    Trash2,
    FolderOpen,
  } from 'lucide-svelte';
  import DirectoryMenu from './DirectoryMenu.svelte';
  import DirectorySearch from './DirectorySearch.svelte';
  import { notebookRows } from './lib/directory';
  import { api, desktop } from './lib/api';
  import {
    absolute,
    noteForPath,
    notebookApi,
    rememberLibrary,
    missingPath,
    prepareImport,
    structureEdits,
    type NotebookLibrary,
    type LibraryItem,
    type OperationOutcome,
  } from './lib/notebook';
  import type { Tab } from './lib/types';
  import { pathKey, sourceVersion } from './lib/types';
  import type { SearchHit } from './lib/workspace';
  import { modalFocus } from './lib/focus';
  import { RefreshCoordinator } from './lib/refresh';
  const refreshes = new RefreshCoordinator<NotebookLibrary>();
  export let library: NotebookLibrary | null = null;
  export let unavailableLibrary = '';
  export let tabs: Tab[] = [];
  export let activePath = '';
  export let ready = false;
  export let revision = 0;
  export let onopen: (path: string, edit?: boolean) => Promise<void>;
  export let onhit: (hit: SearchHit) => Promise<void>;
  export let onbefore: () => Promise<void>;
  export let onafter: (result: OperationOutcome) => Promise<void>;
  export let onrelease: (focusEditor: boolean) => void;
  export let onlink: (item: LibraryItem) => void;
  export let recent: string[] = [];
  export let showSidebar: () => void;
  export let dismissSidebar: () => void;
  let recentVisible = false,
    composing = false;
  function resetView() {
    cancelLink();
    recentVisible = false;
    trashVisible = false;
    quick = null;
  }
  export let onerror: (e: unknown) => void;
  let selected = '',
    sort = 'manual',
    collapsed: string[] = [];
  export let working = false;
  let query = '',
    scope = 'library',
    trashVisible = false,
    dragId = '',
    searchToken = 0;
  let results: { item: LibraryItem; hit?: SearchHit }[] = [],
    skipped = 0,
    lastSearch = '',
    searching = false;
  let form: {
    kind: string;
    item?: LibraryItem;
    name: string;
    parent: string;
    trashId?: string;
  } | null = null;
  let confirmation: { title: string; text: string; resolve: (ok: boolean) => void } | null = null;
  let linkOwner = '';
  $: linkMode = !!linkOwner && linkOwner === activePath;
  $: if (linkOwner && linkOwner !== activePath) cancelLink();
  function cancelLink() {
    linkOwner = '';
    query = '';
  }
  let quick: { kind: string; parent: string; name: string; template: boolean } | null = null;
  let quickError = '';
  $: quickLocation =
    quick?.kind === 'notebook'
      ? '笔记库'
      : library?.items.find((i) => i.id === quick?.parent)?.path || '我的笔记';
  let status = '';
  const colors = ['#68866f', '#6285a8', '#b17c64', '#9a7eaf', '#b39956'];
  const preferences = () => {
    try {
      return JSON.parse(localStorage.getItem('inkdown.notebooks.ui') || '{}');
    } catch {
      return {};
    }
  };
  const pref = preferences();
  selected = pref.selected || '';
  sort = pref.sort || 'manual';
  collapsed = Array.isArray(pref.collapsed) ? pref.collapsed : [];
  scope = pref.scope === 'book' ? 'book' : 'library';
  let lastPath = activePath;
  function revealNote(item: LibraryItem) {
    selected = item.parent;
    trashVisible = false;
    expandTo(selected);
    void tick().then(() =>
      document.querySelector('.note-row.selected')?.scrollIntoView({ block: 'nearest' }),
    );
    if (quick?.kind === 'note') quick.parent = selected;
  }
  // Only follow navigation. Polling or choosing a folder manually must not
  // bring the user back to the folder containing the open document.
  $: if (!ready) lastPath = activePath;
  else if (lastPath !== activePath) {
    lastPath = activePath;
    const item = activePath && noteForPath(library, activePath);
    if (item) revealNote(item);
  }
  $: if (library)
    localStorage.setItem(
      'inkdown.notebooks.ui',
      JSON.stringify({
        selected,
        sort,
        scope,
        collapsed,
      }),
    );
  $: books =
    library?.items.filter((i) => i.kind === 'notebook').sort((a, b) => a.order - b.order) || [];
  $: chosen = library?.items.find((i) => i.id === selected);
  $: bookId = chosen?.kind === 'chapter' ? chosen.parent : chosen?.id;
  $: folders = library?.items.filter((i) => i.kind !== 'note') || [];
  $: rows = notebookRows(library, collapsed, sort);
  $: browsing = !!query.trim() || linkMode || recentVisible || trashVisible;
  $: visibleResults = query.trim()
    ? results
    : otherResults(library, recentVisible, recent, scope, bookId, linkMode);
  function otherResults(
    l: NotebookLibrary | null,
    showRecent: boolean,
    paths: string[],
    searchScope: string,
    book: string | undefined,
    link: boolean,
  ): typeof results {
    if (!l) return [];
    if (showRecent)
      return [...new Set(paths.map(pathKey))].flatMap((path) => {
        const item = noteForPath(l, path);
        return item ? [{ item }] : [];
      });
    if (!link) return [];
    const parents = new Set(
      l.items.filter((i) => i.parent === book && i.kind === 'chapter').map((i) => i.id),
    );
    return l.items
      .filter(
        (i) =>
          i.kind === 'note' &&
          (searchScope === 'library' || i.parent === book || parents.has(i.parent)),
      )
      .map((item) => ({ item }));
  }
  $: if (library && !folders.some((item) => item.id === selected)) selected = books[0]?.id || '';
  $: if (quick?.parent && library && !folders.some((i) => i.id === quick?.parent) && !working) {
    quick = null;
    status = '原目录已不存在，请重新选择新建位置。';
  }
  $: scheduleSearch(composing ? '' : query, scope, bookId, library, revision);
  let searchTimer: ReturnType<typeof setTimeout>;
  function scheduleSearch(
    q: string,
    searchScope: string,
    book: string | undefined,
    l: NotebookLibrary | null,
    _revision: number,
  ) {
    clearTimeout(searchTimer);
    const token = ++searchToken;
    const key = JSON.stringify([q.trim(), searchScope, book, l?.root, l?.revision]);
    if (lastSearch !== key) {
      results = [];
      skipped = 0;
      lastSearch = key;
    }
    if (!q.trim() || !l) {
      results = [];
      searching = false;
      return;
    }
    searching = true;
    searchTimer = setTimeout(async () => {
      let failures = 0;
      const out: typeof results = [];
      try {
        for (const item of l.items.filter(
          (i) =>
            i.kind === 'note' &&
            (searchScope === 'library' ||
              i.parent === book ||
              l.items.find((p) => p.id === i.parent)?.parent === book),
        )) {
          if (token !== searchToken) return;
          const path = absolute(l.root, item.path),
            tab = tabs.find((t) => pathKey(t.path) === pathKey(path));
          let hit: SearchHit | undefined;
          try {
            [hit] = await api.searchDocument(
              path,
              q.trim(),
              false,
              tab ? { path, content: tab.content, sourceVersion: sourceVersion(tab) } : undefined,
            );
          } catch {
            failures++;
          }
          if (hit || item.name.toLowerCase().includes(q.trim().toLowerCase()))
            out.push({ item, hit });
          if (out.length >= 500) break;
        }
        if (token === searchToken) {
          results = out;
          skipped = failures;
        }
      } catch (e) {
        if (token === searchToken) onerror(e);
      } finally {
        if (token === searchToken) searching = false;
      }
    }, 250);
  }
  function confirm(title: string, text: string) {
    return new Promise<boolean>((resolve) => (confirmation = { title, text, resolve }));
  }
  function answer(ok: boolean) {
    const c = confirmation;
    confirmation = null;
    c?.resolve(ok);
  }
  async function run(work: () => Promise<void>, focusEditor = false) {
    if (working) return;
    refreshes.invalidate();
    working = true;
    try {
      await work();
    } catch (e) {
      onerror(e);
    } finally {
      working = false;
      onrelease(focusEditor);
      if (quick) void tick().then(() => document.getElementById('notebook-quick-name')?.focus());
    }
  }
  export async function refresh() {
    if (!library || working) return;
    const root = library.root;
    await refreshes.run(
      () => notebookApi.refresh(root),
      (updated) => {
        if (library?.root === root && !working) library = updated;
      },
    );
  }
  async function openLibrary(create: boolean, retryPath?: string) {
    if (!desktop) throw new Error('笔记库需要在桌面版中使用');
    const path = retryPath || await api.chooseFolder();
    if (typeof path !== 'string') return;
    await onbefore();
    try {
      library = await notebookApi.open(path, create);
    } catch (e) {
      if (!create && missingPath(e))
        throw new Error('找不到笔记库文件夹或其中的 .inkdown/library.json，请检查路径或重新选择笔记库。');
      if (!String(e).includes('元数据损坏')) throw e;
      if (
        !(await confirm(
          '重建笔记库目录？',
          '原元数据会保留为备份，按现有文件夹重新识别笔记。颜色和手动排序会重置；旧回收站文件仍保留在 .inkdown/trash 中。',
        ))
      )
        throw e;
      library = await notebookApi.open(path, false, true);
    }
    rememberLibrary(localStorage, library.root);
    unavailableLibrary = '';
    cancelLink();
    trashVisible = false;
    status = '';
    selected = library.items.find((i) => i.kind === 'notebook')?.id || '';
    quick = null;
    recentVisible = false;
    const current = noteForPath(library, activePath);
    if (current) selected = current.parent;
    const selectedBook = library.items.find((item) => item.id === selected)?.parent;
    collapsed = library.items
      .filter((item) => item.kind !== 'note' && item.id !== selected && item.id !== selectedBook)
      .map((item) => item.id);
    if (create) newForm('note', selected);
  }
  function newForm(kind: string, parent?: string, template = false) {
    quickError = '';
    query = '';
    trashVisible = false;
    linkOwner = '';
    recentVisible = false;
    showSidebar();
    if (parent) selected = parent;
    quick = {
      kind,
      name: '',
      parent:
        parent ??
        (kind === 'notebook'
          ? ''
          : kind === 'chapter'
            ? bookId || ''
            : selected || books[0]?.id || ''),
      template,
    };
    expandTo(quick.parent);
    void tick().then(() => document.getElementById('notebook-quick-name')?.focus());
  }
  export function newNote(template = false) {
    if (working || library?.pending.length) return;
    showSidebar();
    if (!library) {
      void run(() => openLibrary(true));
      return;
    }
    newForm('note', undefined, template);
  }
  async function createQuick() {
    if (!quick || !library || working || library.pending.length) return;
    const q = quick;
    quickError = '';
    await run(async () => {
      try {
        await onbefore();
        library = await notebookApi.refresh(library!.root);
        let parent = q.parent;
        if (q.kind === 'note' && !parent) {
          let book = library.items.find((i) => i.kind === 'notebook');
          if (!book) {
            library = await notebookApi.create(library, '', 'notebook', '我的笔记');
            book = library.items.find((i) => i.kind === 'notebook');
          }
          parent = book!.id;
        }
        const name =
          q.name.trim() ||
          (q.kind === 'note' ? '未命名笔记' : q.kind === 'chapter' ? '新章节' : '新笔记本');
        const ids = new Set(library.items.map((i) => i.id));
        const content = q.template
          ? `# ${name}\n\n## 我的理解\n\n## 参考资料\n\n## 相关知识\n\n## 还没弄懂的问题\n`
          : '';
        library = await notebookApi.create(library, parent, q.kind, name, content);
        const created = library.items.find((i) => !ids.has(i.id));
        quick = null;
        if (created?.kind === 'note') {
          selected = created.parent;
          await onopen(absolute(library.root, created.path), true);
          dismissSidebar();
        } else if (created) {
          selected = created.id;
          if (q.parent) collapsed = collapsed.filter((id) => id !== q.parent);
        }
      } catch (e) {
        quickError = String(e);
        throw e;
      }
    }, q.kind === 'note');
    if (quick === q)
      await tick().then(() => document.getElementById('notebook-quick-name')?.focus());
  }
  export function insertLink() {
    if (!activePath || working) return;
    quick = null;
    trashVisible = false;
    linkOwner = activePath;
    query = '';
    focusSearch();
  }
  export function focusSearch() {
    if (!library || working || form || confirmation) return;
    trashVisible = false;
    recentVisible = false;
    showSidebar();
    void tick().then(() => {
      const input = document.getElementById('notebook-search') as HTMLInputElement;
      input?.focus();
      input?.select();
    });
  }
  function expandTo(id: string) {
    const parent = library?.items.find((i) => i.id === id)?.parent;
    collapsed = collapsed.filter((v) => v !== id && v !== parent);
  }
  export function locate(id: string) {
    resetView();
    showSidebar();
    selected = id;
    expandTo(id);
    void tick().then(() =>
      document.querySelector('.notebook-tree .target')?.scrollIntoView({ block: 'nearest' }),
    );
  }
  function selectFolder(id: string) {
    selected = id;
    if (quick?.kind === 'note') {
      quick.parent = id;
      expandTo(id);
      void tick().then(() => document.getElementById('notebook-quick-name')?.focus());
    } else {
      quick = null;
      collapsed = collapsed.includes(id) ? collapsed.filter((v) => v !== id) : [...collapsed, id];
    }
  }
  function chooseNote(item: LibraryItem, hit?: SearchHit) {
    if (!library || working) return;
    if (linkMode) {
      onlink(item);
      resetView();
      dismissSidebar();
      return;
    }
    void run(async () => {
      if (hit) await onhit(hit);
      else await onopen(absolute(library!.root, item.path));
      resetView();
      revealNote(item);
      dismissSidebar();
    }, true);
  }
  async function submit() {
    if (!form || !library) return;
    const f = form;
    form = null;
    await run(() => structure(f.item!, f.kind, f.parent, f.name, f.trashId));
  }
  async function structure(
    item: LibraryItem,
    action: string,
    parent = '',
    name = '',
    trashId?: string,
  ) {
    if (!library) return;
    await onbefore();
    library = await notebookApi.refresh(library.root);
    const plan = await notebookApi.prepare(library, trashId || item.id, action, parent, name);
    const edits = await structureEdits(library, plan);
    const title =
      action === 'trash'
        ? '移入回收站？'
        : action === 'restore'
          ? '恢复笔记？'
          : '整理笔记位置与名称？';
    const text =
      action === 'trash'
        ? `“${item.name}”及其内容将移入回收站，可恢复。指向它的链接会保留。`
        : `${plan.moves.map((m) => `${m.oldPath} → ${m.newPath}`).join('\n')}\n将更新库内 ${edits.length} 篇笔记的相对链接和图片引用。库外引用不会修改。`;
    if (!(await confirm(title, text))) return;
    let result: OperationOutcome;
    try {
      result = await notebookApi.execute(library.root, plan.id, edits);
    } finally {
      library = await notebookApi.refresh(library.root);
    }
    await onafter(result!);
    if (result!.errors.length) status = result!.errors.join('\n');
    else status = action === 'trash' ? '已移入回收站' : '已完成整理';
  }
  function moveForm(item: LibraryItem) {
    form = { kind: 'move', item, name: item.name, parent: item.parent };
  }
  async function reorder(item: LibraryItem, direction: number) {
    if (!library) return;
    const siblings = library.items
      .filter((i) => i.parent === item.parent && i.kind === item.kind)
      .sort((a, b) => a.order - b.order);
    const index = siblings.findIndex((i) => i.id === item.id),
      next = index + direction;
    if (next < 0 || next >= siblings.length) return;
    [siblings[index], siblings[next]] = [siblings[next], siblings[index]];
    library = await notebookApi.style(
      library,
      siblings.map((i) => i.id),
    );
  }
  async function drop(target: LibraryItem) {
    const item = library?.items.find((i) => i.id === dragId);
    dragId = '';
    if (!item || item.id === target.id || !library) return;
    if (item.kind === target.kind && item.parent === target.parent) {
      const siblings = library.items
        .filter((i) => i.parent === item.parent && i.kind === item.kind)
        .sort((a, b) => a.order - b.order);
      const destination = siblings.findIndex((i) => i.id === target.id);
      siblings.splice(siblings.indexOf(item), 1);
      siblings.splice(destination, 0, item);
      library = await notebookApi.style(
        library,
        siblings.map((i) => i.id),
      );
    } else if (
      (item.kind === 'note' && target.kind !== 'note') ||
      (item.kind === 'chapter' && target.kind === 'notebook')
    )
      await structure(item, 'move', target.id, item.name);
  }
  async function importNotes() {
    if (!library || !selected) return;
    expandTo(selected);
    const sources = await api.chooseFiles();
    if (!sources) return;
    await onbefore();
    const plan = await notebookApi.importPrepare(
      library,
      selected,
      Array.isArray(sources) ? sources : [sources],
    );
    const { prepared, warnings } = await prepareImport(library, plan);
    if (
      !(await confirm(
        '复制导入 Markdown',
        `将导入 ${prepared.length} 篇笔记并复制可读取的本地图片，来源文件保持不变。\n${warnings.join('\n')}`,
      ))
    )
      return;
    const messages: string[] = [];
    for (const p of prepared) {
      try {
        await notebookApi.importCommit(library.root, plan.id, p.file.id, p.content, p.images);
        messages.push(`已导入：${p.file.destination}`);
      } catch (e) {
        messages.push(`失败：${p.file.destination} — ${String(e)}；同批指向它的链接需检查`);
      }
    }
    library = await notebookApi.refresh(library.root);
    status = messages.join('\n');
  }
  async function recover(operation: string) {
    if (!library) return;
    await onbefore();
    let result = await notebookApi.recover(library.root, operation);
    if (
      result.errors.length &&
      (await confirm(
        '保留后来修改的文件并完成整理？',
        result.errors.join('\n') + '\n这些文件不会被覆盖，相关链接需要手动检查。',
      ))
    )
      result = await notebookApi.recover(library.root, operation, true);
    library = await notebookApi.refresh(library.root);
    await onafter(result);
    status = result.complete ? '已恢复操作' : result.errors.join('\n');
  }
  onMount(() => {
    const modalKeys = (event: KeyboardEvent) => {
      if (event.key === 'Escape' && !event.isComposing && !form && !confirmation && browsing) {
        event.stopPropagation();
        resetView();
        return;
      }
      if (form || confirmation) {
        event.stopPropagation();
        if (event.key === 'Escape') {
          event.preventDefault();
          if (confirmation) answer(false);
          else form = null;
        }
      }
    };
    document.addEventListener('keydown', modalKeys);
    let stopped = false;
    const timer = setInterval(() => {
      if (!stopped && !working && library && !library.pending.length) void refresh().catch(onerror);
    }, 10000);
    return () => {
      refreshes.invalidate();
      stopped = true;
      document.removeEventListener('keydown', modalKeys);
      clearInterval(timer);
      clearTimeout(searchTimer);
      searchToken++;
      answer(false);
    };
  });
</script>

{#if !library}
  <div class="notebook-welcome">
    <BookOpen size={30} />
    {#if unavailableLibrary}
      <h2>找不到上次的笔记库</h2>
      <p style="overflow-wrap: anywhere">{unavailableLibrary}</p>
      <p>请检查文件夹和其中的 .inkdown/library.json。若已移动，请打开新位置。</p>
      <button disabled={working} on:click={() => run(() => openLibrary(false, unavailableLibrary))}>重试原路径</button>
      <button disabled={working} title="只清除路径记录，保留磁盘文件" on:click={() => {
        rememberLibrary(localStorage, '');
        unavailableLibrary = '';
      }}>忘记此路径</button>
    {:else}
      <h2>把知识收进墨页</h2>
      <p>按科目建立笔记本，逐页整理你的理解。</p>
    {/if}
    <button class="primary" disabled={!ready || working} on:click={() => run(() => openLibrary(true))}
      >创建笔记库</button
    >
    <button disabled={!ready || working} on:click={() => run(() => openLibrary(false))}>打开已有笔记库</button
    >
    <small>新库请选择空文件夹。笔记和图片都保存在本地。</small>
  </div>
{:else}
  <DirectorySearch
    id="notebook-search"
    label="搜索笔记"
    placeholder="搜标题或正文"
    createLabel="新建笔记"
    location={chosen?.path || '我的笔记'}
    disabled={working || !!library.pending.length}
    bind:query
    bind:composing
    onsearch={() => {
      recentVisible = false;
      trashVisible = false;
      quick = null;
    }}
    oncreate={() => newNote()}
  />
  {#if library.pending.length}<div class="notebook-warning">
      存在未完成的文件操作，自动保存已暂停。
      {#each library.pending as operation}<button
          disabled={working}
          on:click={() => run(() => recover(operation))}>恢复操作</button
        >{/each}
    </div>{/if}
  <div class="directory-heading">
    {#if browsing}
      <button class="return-tree" on:click={resetView}
        ><ArrowLeft size={15} />{linkMode ? '取消插入链接' : '返回目录'}</button
      >
      {#if query.trim() || linkMode}
        <select aria-label="搜索范围" bind:value={scope}
          ><option value="library">整个笔记库</option><option value="book" disabled={!bookId}
            >当前笔记本</option
          ></select
        >
      {:else}<span>{trashVisible ? '回收站' : '最近打开'}</span>{/if}
    {:else}
      <span class="grow">我的笔记本</span>
      <button
        class="nav-icon"
        title="新建笔记本"
        aria-label="新建笔记本"
        disabled={working || !!library.pending.length}
        on:click={() => newForm('notebook')}><Plus size={16} /></button
      >
      <DirectoryMenu label="笔记本目录操作">
        <button disabled={working || !!library.pending.length} on:click={() => newNote(true)}
          >模板新建</button
        >
        <button
          disabled={working || !selected || !!library.pending.length}
          on:click={() => run(importNotes)}>导入 Markdown</button
        >
        <label
          >笔记排序<select aria-label="笔记排序" bind:value={sort}
            ><option value="manual">手动排序</option><option value="recent">最近修改</option
            ></select
          ></label
        >
        <button
          on:click={() => {
            quick = null;
            collapsed = folders.map((f) => f.id);
          }}>全部收起</button
        >
        <button
          disabled={working}
          on:click={() =>
            run(async () => {
              library = await notebookApi.refresh(library!.root);
            })}>刷新</button
        >
        <hr />
        <button disabled={working} on:click={() => run(() => openLibrary(false))}>切换笔记库</button
        >
        <button disabled={working} on:click={() => run(() => openLibrary(true))}
          >创建另一个笔记库</button
        >
      </DirectoryMenu>
    {/if}
  </div>
  <nav class="side-content notebook-tree" aria-label="笔记本与章节">
    {#if linkMode}<p class="side-hint">选择要链接的笔记</p>{/if}
    {#if trashVisible}
      {#each library.trash as trash}
        <article class="trash-row">
          <strong>{trash.items[0]?.name}</strong><small>{trash.originalPath}</small>
          <button
            disabled={working}
            on:click={() => run(() => structure(trash.items[0], 'restore', '', '', trash.id))}
            >恢复原位置</button
          >
          <button
            on:click={() =>
              (form = {
                kind: 'restore',
                item: trash.items[0],
                name: trash.items[0].name,
                parent: trash.items[0].parent,
                trashId: trash.id,
              })}>恢复到…</button
          >
        </article>
      {:else}<p class="side-hint">回收站为空</p>{/each}
    {:else if browsing}
      {#if searching}<p class="side-hint">正在搜索…</p>{/if}
      {#if skipped}<p class="side-hint" role="status">
          有 {skipped} 篇笔记无法读取正文，仅匹配标题
        </p>{/if}
      {#each visibleResults as result (result.item.id)}
        <button
          class="note-result"
          disabled={working}
          on:click={() => chooseNote(result.item, result.hit)}
        >
          <strong>{result.item.name}</strong><small>{result.item.path}</small>
          <span
            >{result.hit?.snippet || library.summaries[result.item.id]?.excerpt || '空白笔记'}</span
          >
        </button>
      {:else}{#if !searching}<p class="side-hint">
            {recentVisible ? '还没有打开过笔记' : '没有找到匹配的笔记'}
          </p>{/if}{/each}
    {:else}
      {#each rows as row (row.item.id)}
        {@const item = row.item}
        {@const isNote = item.kind === 'note'}
        {@const expanded = !collapsed.includes(item.id)}
        {@const active =
          isNote && pathKey(activePath) === pathKey(absolute(library.root, item.path))}
        <!-- svelte-ignore a11y_no_static_element_interactions -->
        <div
          class="tree-item"
          class:book-row={item.kind === 'notebook'}
          class:note-row={isNote}
          class:selected={active}
          class:target={item.id === selected}
          style:--level={row.depth}
          draggable={!working && (!isNote || sort === 'manual')}
          on:dragstart={() => (dragId = item.id)}
          on:dragend={() => (dragId = '')}
          on:dragover|preventDefault
          on:drop|preventDefault|stopPropagation={() => run(() => drop(item))}
        >
          <button
            class="tree-row"
            title={item.path}
            disabled={working}
            aria-current={active ? 'page' : undefined}
            aria-expanded={isNote ? undefined : expanded}
            on:click={() => (isNote ? chooseNote(item) : selectFolder(item.id))}
          >
            {#if isNote}<FileText size={15} />
            {:else}
              {#if expanded}<ChevronDown size={14} />{:else}<ChevronRight size={14} />{/if}
              {#if item.kind === 'notebook'}<Book
                  size={17}
                  color={item.color}
                />{:else if expanded}<FolderOpen size={16} />{:else}<Folder size={16} />{/if}
            {/if}
            <span class="truncate">{item.name}</span>
          </button>
          {#if !isNote}
            <button
              class="nav-icon quick-plus"
              disabled={working || !!library.pending.length}
              aria-label={`在 ${item.name} 新建笔记`}
              title={`在 ${item.path} 新建笔记`}
              on:click={() => newForm('note', item.id)}><Plus size={15} /></button
            >
          {/if}
          <DirectoryMenu label={`管理 ${item.name}`}>
            {#if item.kind === 'notebook'}
              <button on:click={() => newForm('chapter', item.id)}>新建章节</button>
            {/if}
            <button on:click={() => moveForm(item)}
              >{item.kind === 'notebook' ? '重命名' : '重命名或移动'}</button
            >
            {#if !isNote || sort === 'manual'}
              <button on:click={() => run(() => reorder(item, -1))}>上移</button>
              <button on:click={() => run(() => reorder(item, 1))}>下移</button>
            {/if}
            {#if item.kind === 'notebook'}
              <div class="notebook-colors">
                {#each colors as color}
                  <button
                    style:background={color}
                    aria-label={`颜色 ${color}`}
                    aria-pressed={color === item.color}
                    on:click={() =>
                      run(async () => {
                        library = await notebookApi.style(library!, [item.id], color);
                      })}
                  ></button>
                {/each}
              </div>
            {/if}
            <button class="danger-text" on:click={() => run(() => structure(item, 'trash'))}
              >移入回收站</button
            >
          </DirectoryMenu>
        </div>
        {#if quick && quick.parent === item.id}
          <QuickCreate
            kind={quick.kind}
            bind:name={quick.name}
            template={quick.template}
            location={quickLocation}
            busy={working}
            error={quickError}
            oncreate={createQuick}
            oncancel={() => (quick = null)}
          />
        {/if}
      {/each}
      {#if quick && !quick.parent}
        <QuickCreate
          kind={quick.kind}
          bind:name={quick.name}
          template={quick.template}
          location={quickLocation}
          busy={working}
          error={quickError}
          oncreate={createQuick}
          oncancel={() => (quick = null)}
        />
      {:else if !books.length}<p class="side-hint">
          点「新建」直接写笔记，或点「＋」先建一个笔记本。
        </p>{/if}
    {/if}
  </nav>
  {#if status}<div class="notebook-notice" role="status">
      <button aria-label="关闭笔记提示" on:click={() => (status = '')}>×</button>{status}
    </div>{/if}
  {#if library.warnings.length}<details class="notebook-warning">
      <summary>有 {library.warnings.length} 项读取提示</summary>{library.warnings.join('\n')}
    </details>{/if}
  <div class="side-footer">
    <button
      on:click={() => {
        const show = !recentVisible;
        resetView();
        recentVisible = show;
      }}><History size={15} />最近打开</button
    >
    <button
      on:click={() => {
        const show = !trashVisible;
        resetView();
        trashVisible = show;
      }}><Trash2 size={15} />回收站 ({library.trash.length})</button
    >
  </div>
{/if}
{#if form}<div class="feature-overlay">
    <div
      class="feature-dialog settings-dialog"
      role="dialog"
      aria-modal="true"
      aria-label="笔记管理"
      tabindex="-1"
      use:modalFocus
    >
      <form on:submit|preventDefault={submit}>
        <header>
          <h2>
            {form.kind === 'move'
              ? '重命名或移动'
              : form.kind === 'restore'
                ? '恢复到指定位置'
                : `新建${form.kind === 'notebook' ? '笔记本' : form.kind === 'chapter' ? '章节' : '笔记'}`}
          </h2>
          <button type="button" aria-label="关闭" on:click={() => (form = null)}>×</button>
        </header>
        <label
          >名称<input aria-label="名称" required maxlength="100" bind:value={form.name} /></label
        >{#if form.kind !== 'notebook' && form.item?.kind !== 'notebook'}<label
            >位置<select aria-label="位置" required bind:value={form.parent}
              >{#each folders.filter( (i) => (form?.kind === 'chapter' || form?.item?.kind === 'chapter' ? i.kind === 'notebook' : true) ) as folder}<option
                  value={folder.id}>{folder.path}</option
                >{/each}</select
            ></label
          >{/if}
        <footer>
          <button type="button" on:click={() => (form = null)}>取消</button><button
            class="primary"
            type="submit">确定</button
          >
        </footer>
      </form>
    </div>
  </div>{/if}
{#if confirmation}<div class="feature-overlay">
    <div
      class="feature-dialog"
      role="dialog"
      aria-modal="true"
      aria-label={confirmation.title}
      tabindex="-1"
      use:modalFocus
    >
      <h2>{confirmation.title}</h2>
      <p class="notebook-confirm-text">{confirmation.text}</p>
      <footer>
        <button on:click={() => answer(false)}>取消</button><button
          class="primary"
          on:click={() => answer(true)}>确定</button
        >
      </footer>
    </div>
  </div>{/if}
