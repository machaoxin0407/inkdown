import { normalizeZoom } from './zoom';
import { pathKey, type Tab } from './types';

export type Settings = {
  theme: 'system' | 'light' | 'dark';
  sidebar: boolean;
  ratio: number;
  zoom: number;
  recent: string[];
  workspace: string;
  paths: string[];
  activePath: string;
  editorOnlyPaths: string[];
};

export type Mode = 'read' | 'edit' | 'split';
type View = Pick<Tab, 'edit' | 'editorOnly'>;
export function modeOf(tab?: View): Mode {
  return !tab?.edit ? 'read' : tab.editorOnly ? 'edit' : 'split';
}
export function modeChange(tab: View, mode: Mode): View {
  return { edit: mode !== 'read', editorOnly: mode === 'read' ? tab.editorOnly : mode === 'edit' };
}
export function nextTheme(theme: Settings['theme']): Settings['theme'] {
  return theme === 'system' ? 'light' : theme === 'light' ? 'dark' : 'system';
}
export function isDark(theme: Settings['theme'], systemDark: boolean) {
  return theme === 'system' ? systemDark : theme === 'dark';
}
export function progressPercent(value?: number) {
  return Number.isFinite(value) ? Math.max(0, Math.min(100, Math.round(value! * 100))) : 0;
}

const paths = (value: unknown): string[] =>
  Array.isArray(value) ? value.filter((p): p is string => typeof p === 'string') : [];
const key = 'inkdown.settings';
export function loadSettings(storage: Pick<Storage, 'getItem'>): Settings {
  let value: Partial<Settings> = {};
  try {
    value = JSON.parse(storage.getItem(key) || '{}') ?? {};
  } catch {
    /* Use defaults. */
  }
  return {
    theme: value.theme === 'light' || value.theme === 'dark' ? value.theme : 'system',
    sidebar: typeof value.sidebar === 'boolean' ? value.sidebar : true,
    ratio: Math.max(28, Math.min(72, Number(value.ratio) || 48)),
    zoom: normalizeZoom(value.zoom),
    recent: paths(value.recent).slice(0, 12),
    workspace: typeof value.workspace === 'string' ? value.workspace : '',
    activePath: typeof value.activePath === 'string' ? value.activePath : '',
    paths: paths(value.paths),
    editorOnlyPaths: paths(value.editorOnlyPaths),
  };
}
export function saveSettings(
  storage: Pick<Storage, 'setItem'>,
  state: Omit<Settings, 'paths' | 'editorOnlyPaths'>,
  tabs: readonly Pick<Tab, 'path' | 'editorOnly'>[],
) {
  try {
    storage.setItem(
      key,
      JSON.stringify({
        ...state,
        paths: tabs.map((t) => t.path).filter(Boolean),
        editorOnlyPaths: tabs.filter((t) => t.path && t.editorOnly).map((t) => pathKey(t.path)),
      }),
    );
  } catch {
    /* The host may disable storage. */
  }
}
