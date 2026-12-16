import { describe, expect, it } from 'vitest';
import { fileCrumbs, fileFolders, notebookRows } from '../src/lib/directory';
import type { LibraryItem, NotebookLibrary } from '../src/lib/notebook';

const item = (kind: LibraryItem['kind'], id: string, parent: string, order = 0): LibraryItem => ({
  kind,
  id,
  parent,
  order,
  name: id,
  path: id,
  color: '#68866f',
});
const library: NotebookLibrary = {
  root: 'C:/资料',
  revision: '1',
  pending: [],
  warnings: [],
  trash: [],
  items: [
    item('notebook', '网络', ''),
    item('note', '提纲', '网络'),
    item('chapter', '传输层', '网络'),
    item('note', 'TCP', '传输层'),
    item('note', 'UDP', '传输层', 1),
    item('notebook', '数学', '', 1),
  ],
  summaries: { TCP: { excerpt: '', updatedAt: 1 }, UDP: { excerpt: '', updatedAt: 2 } },
};
describe('single sidebar', () => {
  it('places chapters before direct notes and keeps manual order among siblings', () => {
    const rows = notebookRows(library, [], 'manual');
    expect(rows.map((r) => r.item.id)).toEqual(['网络', '传输层', 'TCP', 'UDP', '提纲', '数学']);
    expect(rows.map((r) => r.depth)).toEqual([0, 1, 2, 2, 1, 0]);
  });
  it('collapses nested groups independently', () => {
    expect(notebookRows(library, ['传输层'], 'manual').map((r) => r.item.id)).toEqual([
      '网络',
      '传输层',
      '提纲',
      '数学',
    ]);
    expect(notebookRows(library, ['网络'], 'manual').map((r) => r.item.id)).toEqual([
      '网络',
      '数学',
    ]);
  });
  it('recent sorting does not change manual positions or move notes across parents', () => {
    expect(notebookRows(library, [], 'recent').map((r) => r.item.id)).toEqual([
      '网络',
      '传输层',
      'UDP',
      'TCP',
      '提纲',
      '数学',
    ]);
    expect(notebookRows(library, [], 'manual')[2].item.id).toBe('TCP');
  });
  it('uses the workspace boundary and real folder paths for breadcrumbs', () => {
    expect(fileCrumbs('D:\\课 件', 'd:/课 件/图论/树.md')).toEqual([
      { path: 'D:\\课 件', name: '课 件' },
      { path: 'D:\\课 件\\图论', name: '图论' },
    ]);
    expect(fileFolders('D:\\课', 'D:\\课程\\树.md')).toEqual([]);
    expect(fileFolders('D:\\', 'D:\\课程\\树.md')).toEqual(['D:\\', 'D:\\课程']);
  });
});
