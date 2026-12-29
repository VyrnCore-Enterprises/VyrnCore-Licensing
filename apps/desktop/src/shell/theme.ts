import { useEffect, useSyncExternalStore } from 'react';
import type { Session } from '../api/session';

export type Theme = 'system' | 'light' | 'dark';
export const themes: [Theme, string][] = [['system', 'Come Windows'], ['light', 'Chiaro'], ['dark', 'Scuro']];

const KEY = 'theme';
const listeners = new Set<() => void>();
const light = () => window.matchMedia?.('(prefers-color-scheme: light)');

function chosen(): Theme {
  const saved = globalThis.localStorage?.getItem(KEY);
  return saved === 'light' || saved === 'dark' ? saved : 'system';
}

export function paint() {
  const theme = chosen();
  const resolved = theme === 'system' ? (light()?.matches ? 'light' : 'dark') : theme;
  document.documentElement.dataset.theme = resolved;
}

export function useTheme(session?: Session) {
  const theme = useSyncExternalStore(
    (listener) => {
      listeners.add(listener);
      return () => listeners.delete(listener);
    },
    chosen,
  );
  useEffect(() => {
    paint();
    void session?.desktop?.setTheme(theme === 'system' ? null : theme);
    const media = light();
    media?.addEventListener('change', paint);
    return () => media?.removeEventListener('change', paint);
  }, [theme, session]);
  const setTheme = (next: Theme) => {
    globalThis.localStorage?.setItem(KEY, next);
    listeners.forEach((listener) => listener());
  };
  return [theme, setTheme] as const;
}
