import type { LibraryItem, NotebookLibrary } from './notebook';
import { basename, pathKey } from './types';

export function notebookRows(library: NotebookLibrary | null, collapsed: string[], sort: string) {
  const rows: { item: LibraryItem; depth: number }[] = [];
  if (!library) return rows;
  const hidden = new Set(collapsed);
  const groups = new Map<string, LibraryItem[]>();
  for (const item of library.items) {
    const siblings = groups.get(item.parent) || [];
    siblings.push(item);
    groups.set(item.parent, siblings);
  }
  function append(parent: string, depth: number) {
    const items = groups.get(parent);
    if (!items) return;
    items.sort((a, b) => {
      if (a.kind !== b.kind) return a.kind === 'note' ? 1 : -1;
      if (sort === 'recent' && a.kind === 'note') {
        const delta =
          (library?.summaries[b.id]?.updatedAt || 0) - (library?.summaries[a.id]?.updatedAt || 0);
        if (delta) return delta;
      }
      return a.order - b.order;
    });
    for (const item of items) {
      rows.push({ item, depth });
      if (depth < 2 && item.kind !== 'note' && !hidden.has(item.id)) append(item.id, depth + 1);
    }
  }
  append('', 0);
  return rows;
}

export function fileFolders(workspace: string, path: string, directory = false) {
  if (!workspace) return [];
  const folders = [workspace];
  const prefix = pathKey(workspace).replace(/\/$/, '') + '/';
  if (directory && pathKey(workspace) === pathKey(path)) return folders;
  if (!pathKey(path).startsWith(prefix)) return path ? [] : folders;
  const parts = path.slice(prefix.length).split(/[\\/]/);
  if (!directory) parts.pop();
  for (let i = 0; i < parts.length; i++) {
    folders.push(
      folders.at(-1)!.replace(/[\\/]$/, '') + (workspace.includes('\\') ? '\\' : '/') + parts[i],
    );
  }
  return folders;
}

export function fileCrumbs(workspace: string, path: string) {
  return fileFolders(workspace, path).map((p) => ({ name: basename(p), path: p }));
}
