import { describe, expect, it } from 'vitest';
import {
  isDark,
  loadSettings,
  modeChange,
  modeOf,
  nextTheme,
  progressPercent,
  saveSettings,
} from '../src/lib/shell';

describe('workspace shell', () => {
  it('retains the editor layout while reading', () => {
    const editor = modeChange({ edit: false }, 'edit');
    expect(modeOf(editor)).toBe('edit');
    const reading = modeChange(editor, 'read');
    expect(modeOf(reading)).toBe('read');
    expect(reading.editorOnly).toBe(true);
    expect(modeOf(modeChange(reading, 'split'))).toBe('split');
  });

  it('follows system colors only in system mode', () => {
    expect(isDark('system', true)).toBe(true);
    expect(isDark('light', true)).toBe(false);
    expect(isDark('dark', false)).toBe(true);
    expect(nextTheme(nextTheme(nextTheme('system')))).toBe('system');
  });

  it('restores saved paths and excludes unnamed tabs', () => {
    const data = new Map<string, string>();
    const storage = {
      getItem: (key: string) => data.get(key) ?? null,
      setItem: (key: string, value: string) => {
        data.set(key, value);
      },
    };
    const state = loadSettings(storage);
    saveSettings(storage, { ...state, theme: 'dark', zoom: 120 }, [
      { path: 'C:/Page.md', editorOnly: true },
      { path: '', editorOnly: true },
    ]);
    expect(data.has('inkdown.settings')).toBe(true);
    expect(loadSettings(storage)).toEqual({
      ...state,
      theme: 'dark',
      zoom: 120,
      paths: ['C:/Page.md'],
      editorOnlyPaths: ['c:/page.md'],
    });
  });

  it('handles malformed or inaccessible settings', () => {
    expect(loadSettings({ getItem: () => '{' })).toEqual(
      loadSettings({
        getItem: () => {
          throw Error();
        },
      }),
    );
    expect(
      loadSettings({
        getItem: () => JSON.stringify({ theme: 1, ratio: 99, paths: [1, 'a'], sidebar: 'no' }),
      }),
    ).toMatchObject({ theme: 'system', ratio: 72, paths: ['a'], sidebar: true });
  });

  it('constrains the progress indicator during reflow', () => {
    expect([undefined, NaN, -1, 0.539, 1.2].map(progressPercent)).toEqual([0, 0, 0, 54, 100]);
  });
});
