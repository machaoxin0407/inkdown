import { describe, it, expect, vi, afterEach } from 'vitest';
import {
  restoreLibrary,
  rememberLibrary,
  missingRestoredNote,
  markdownDestinations,
  relocateContent,
  relativePath,
  NoteAutosave,
  notebookApi,
  prepareImport,
  structureEdits,
  type LibraryItem,
  type NotebookLibrary,
} from '../src/lib/notebook';
import { api } from '../src/lib/api';
import { localReference, type Tab } from '../src/lib/types';
import { captureInsertion, changeDocument, documentStates } from '../src/lib/document-state';

describe('portable notebook links', () => {
  afterEach(() => vi.restoreAllMocks());
  const library: NotebookLibrary = {
    root: 'C:/库',
    revision: '1',
    items: [],
    trash: [],
    summaries: {},
    pending: [],
    warnings: [],
  };
  function savedLibrary() {
    const data = new Map<string, string>([['inkdown.notebooks.root', library.root]]);
    return {
      get length() { return data.size; },
      clear: () => data.clear(),
      key: (index: number) => [...data.keys()][index] ?? null,
      getItem: (key: string) => data.get(key) ?? null,
      setItem: (key: string, value: string) => { data.set(key, value); },
      removeItem: (key: string) => { data.delete(key); },
    } satisfies Storage;
  }
  it.each([2, 3])('defers missing library on Windows error %i until manual retry', async (code) => {
    const port = savedLibrary();
    const error = '找不到路径 (os error ' + code + ')';
    const open = vi.fn().mockRejectedValueOnce(error).mockResolvedValue(library);
    for (let launch = 0; launch < 2; launch++) {
      expect(await restoreLibrary(port, open)).toEqual({ library: null, unavailable: library.root });
    }
    expect(open).toHaveBeenCalledTimes(1);
    expect(missingRestoredNote(library.root, 'c:/库/a.md', error)).toBe(true);
    expect(missingRestoredNote(library.root, 'c:/库2/a.md', error)).toBe(false);
    rememberLibrary(port, library.root);
    expect((await restoreLibrary(port, open)).library).toBe(library);
    expect(port.length).toBe(1);
  });
  it.each(['权限不足 (os error 5)', '笔记库元数据损坏'])('preserves restore errors: %s', async (error) => {
    const port = savedLibrary();
    await expect(restoreLibrary(port, vi.fn().mockRejectedValue(error))).rejects.toBe(error);
  });
  const document = (path: string, content: string) => ({
    path,
    content,
    bom: false,
    fingerprint: '1',
    newline: 'LF' as const,
  });
  it('does not redirect live links when restoring a trashed namesake under another name', async () => {
    const note = (id: string, name: string): LibraryItem => ({
      id,
      name,
      path: 'Book/' + name + '.md',
      parent: 'book',
      kind: 'note',
      order: 0,
      color: '',
    });
    const items = [note('new', 'A'), note('index', 'B')];
    vi.spyOn(api, 'read').mockImplementation(async (path) =>
      document(path, path.includes('trash') ? '[self](A.md)' : '[new](A.md)'),
    );
    const edits = await structureEdits(
      { ...library, items },
      {
        action: 'restore',
        id: 'restore',
        revision: '1',
        moves: [{ oldPath: '.inkdown/trash/old/A.md', newPath: 'Book/A2.md' }],
        mappings: [{ oldPath: 'Book/A.md', newPath: 'Book/A2.md' }],
        next: { items: [...items, note('old', 'A2')], trash: [] },
      },
    );
    expect(edits).toMatchObject([{ path: 'Book/A2.md', content: '[self](A2.md)' }]);
  });
  it('opens local links with parameters without treating escaped delimiters as parameters', () => {
    expect(localReference('C:/book/b.md', 'a%23b.md?x=1#intro')).toBe('C:/book/a#b.md');
  });
  it.each([
    '[![图][图源]](https://example.com)\n\n[图源]: a.png#detail',
    '> ![图][图源]\n>\n> [图源]: a.png#detail',
  ])('imports nested reference images and retains fragments in %s', async (content) => {
    const probe = vi.spyOn(notebookApi, 'probeImage').mockResolvedValue({ fingerprint: 'ok' });
    const source = 'C:/资料/说明.md';
    const { prepared, warnings } = await prepareImport(library, {
      id: 'import',
      parent: 'book',
      revision: '1',
      warnings: [],
      files: [
        { id: 'note', source, destination: 'Book/说明.md', document: document(source, content) },
      ],
    });
    expect(probe).toHaveBeenCalledWith('C:/资料/a.png');
    expect(warnings).toEqual([]);
    expect(prepared[0].content).toBe(content.replace('a.png', '../assets/note/image-1.png'));
  });
  it('relocates outgoing pictures and incoming links without touching code or prose', () => {
    const source =
      '# 理解\n\n![图](../assets/pic.png "图")\n[相关](<../Book B/Other.md#概念>)\n`[例](A.md)`\n```md\n![图](../assets/pic.png)\n```\n';
    const next = relocateContent(source, 'C:/库/Book/A.md', 'C:/库/Book/章/A.md', []);
    expect(next).toContain('![图](../../assets/pic.png "图")');
    expect(next).toContain('[相关](<../../Book%20B/Other.md#概念>)');
    expect(next).toContain('`[例](A.md)`');
    expect(next).toContain('```md\n![图](../assets/pic.png)');
    const incoming = relocateContent(
      '[知识](Book/A.md?x=1#段)',
      'C:/库/Index.md',
      'C:/库/Index.md',
      [{ oldPath: 'C:/库/Book/A.md', newPath: 'C:/库/Book/章/A.md' }],
    );
    expect(incoming).toBe('[知识](Book/%E7%AB%A0/A.md?x=1#段)');
  });
  it('finds inline and reference images, escaped labels, and shared definitions', () => {
    const source =
      '![图][shared]\n[下载][shared]\n\n[shared]: <assets/图 1.png> "title"\n\n![直接](a.png)\n[网页](https://example.com)';
    const spans = markdownDestinations(source);
    expect(spans.filter((s) => s.image)).toHaveLength(2);
    expect(spans.some((s) => s.href.includes('%E5%9B%BE') && s.image)).toBe(true);
    expect(relocateContent(source, 'C:/库/原.md', 'C:/库/章节/原.md', [])).toContain(
      '[shared]: <../assets/%E5%9B%BE%201.png> "title"',
    );
  });
  it('includes an image used as a link label', () => {
    expect(
      markdownDestinations('[![图](assets/a.png)](https://example.com)')
        .filter((s) => s.image)
        .map((s) => s.href),
    ).toEqual(['assets/a.png']);
  });
  it('keeps asynchronous insertion points on their owner without swallowing newly typed text', () => {
    const bookmark = captureInsertion('pending-image', 3);
    const content = changeDocument('pending-image', 'abc', { from: 3, insert: '继续输入' });
    expect(bookmark.point).toEqual({ from: 7, to: 7 });
    expect(
      changeDocument('pending-image', content, { ...bookmark.point, insert: '![图](a.png)' }),
    ).toBe('abc继续输入![图](a.png)');
    bookmark.release();
    documentStates.delete('pending-image');
  });
  it('leaves external URLs, anchors, code and malformed destinations unchanged', () => {
    const source =
      '[web](https://x.com)\n[mail](mailto:a@b.com)\n[anchor](#a)\n\n    [code](old.md)\n\n[bad](<unfinished';
    expect(relocateContent(source, 'C:/a.md', 'C:/b/a.md', [])).toBe(source);
    expect(relativePath('C:/库/甲/一.md', 'c:/库/乙/二.md')).toBe('../乙/二.md');
  });
});

describe('note autosave ownership and serialization', () => {
  afterEach(() => vi.useRealTimers());
  const tab = (id: string, content: string): Tab => ({
    id,
    path: `C:/${id}.md`,
    name: id,
    content,
    saved: '',
    fingerprint: 'v1',
    bom: false,
    newline: 'LF',
    scroll: 0,
    edit: true,
    external: false,
    revision: 0,
  });
  it('waits for the owning save when undo makes a note look clean before close', async () => {
    const note = { ...tab('a', 'B'), saved: 'A' };
    let release!: () => void;
    const gate = new Promise<void>((resolve) => {
      release = resolve;
    });
    const queue = new NoteAutosave(async () => {
      const snapshot = note.content;
      await gate;
      note.saved = snapshot;
      return true;
    });
    void queue.flush('a');
    await Promise.resolve();
    note.content = 'A';
    queue.track(note);
    await queue.waitFor('b');
    const closing = queue.waitFor('a').then(() => note.content !== note.saved);
    await Promise.resolve();
    release();
    expect(await closing).toBe(true);
    queue.dispose();
  });
  it('cancels an automatic save already queued behind another write', async () => {
    const save = vi.fn(async () => true),
      a = new NoteAutosave(save);
    let release!: (ok: boolean) => void;
    const manual = a.serial('a', () => new Promise<boolean>((r) => (release = r)));
    await Promise.resolve();
    const pending = a.flush('a');
    a.cancel('a');
    release(true);
    await manual;
    await pending;
    expect(save).not.toHaveBeenCalled();
    a.dispose();
  });
  it('handles rejected saves without an unhandled rejection and allows explicit retry', async () => {
    const save = vi.fn().mockRejectedValueOnce(Error('I/O')).mockResolvedValue(true),
      a = new NoteAutosave(save);
    expect(await a.flush('a')).toBe(false);
    expect(a.blocked.has('a')).toBe(true);
    a.resume('a');
    expect(await a.flush('a')).toBe(true);
    a.dispose();
  });
  it('reschedules the same content after a paused flush or cancellation', async () => {
    vi.useFakeTimers();
    const save = vi.fn(async () => true),
      a = new NoteAutosave(save),
      note = tab('a', 'unchanged');
    a.track(note);
    a.paused = true;
    await vi.advanceTimersByTimeAsync(2000);
    expect(save).not.toHaveBeenCalled();
    a.paused = false;
    a.track(note);
    await vi.advanceTimersByTimeAsync(2000);
    expect(save).toHaveBeenCalledOnce();
    a.cancel('a');
    a.track(note);
    await vi.advanceTimersByTimeAsync(2000);
    expect(save).toHaveBeenCalledTimes(2);
    a.dispose();
  });
  it('does not run queued automatic work after disposal', async () => {
    const save = vi.fn(async () => true),
      a = new NoteAutosave(save);
    const p = a.flush('a');
    a.dispose();
    await p;
    expect(save).not.toHaveBeenCalled();
  });
  it('saves each owning note after idle, not the active note', async () => {
    vi.useFakeTimers();
    const save = vi.fn(async () => true),
      a = new NoteAutosave(save);
    a.track(tab('a', 'A'));
    await vi.advanceTimersByTimeAsync(1000);
    a.track(tab('b', 'B'));
    await vi.advanceTimersByTimeAsync(1000);
    expect(save.mock.calls).toEqual([['a']]);
    await vi.advanceTimersByTimeAsync(1000);
    expect(save.mock.calls).toEqual([['a'], ['b']]);
    a.dispose();
  });
  it('flushes continuous typing after ten seconds and serializes manual writes', async () => {
    vi.useFakeTimers();
    let finish: (ok: boolean) => void = () => {};
    const save = vi.fn(() => new Promise<boolean>((resolve) => (finish = resolve))),
      a = new NoteAutosave(save);
    for (let n = 0; n < 10; n++) {
      a.track(tab('a', String(n)));
      await vi.advanceTimersByTimeAsync(1000);
    }
    expect(save).toHaveBeenCalledTimes(1);
    const manual = vi.fn(async () => true),
      task = a.serial('a', manual);
    await Promise.resolve();
    expect(manual).not.toHaveBeenCalled();
    finish(true);
    await task;
    expect(manual).toHaveBeenCalledOnce();
    a.dispose();
  });
  it('blocks a failed note until resumed and never schedules external conflicts', async () => {
    vi.useFakeTimers();
    const save = vi.fn(async () => false),
      a = new NoteAutosave(save);
    a.track({ ...tab('external', 'x'), external: true });
    a.track(tab('a', '1'));
    await vi.advanceTimersByTimeAsync(2000);
    expect(a.blocked.has('a')).toBe(true);
    a.track(tab('a', '2'));
    await vi.advanceTimersByTimeAsync(10000);
    expect(save).toHaveBeenCalledTimes(1);
    a.resume('a');
    a.track(tab('a', '2'));
    await vi.advanceTimersByTimeAsync(2000);
    expect(save).toHaveBeenCalledTimes(2);
    a.dispose();
  });
});
