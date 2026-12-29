import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
import { isTauri } from '@tauri-apps/api/core';
import { StrictMode } from 'react';
import { createRoot } from 'react-dom/client';
import type { Session } from './api/session';
import { tauriSession } from './api/tauri';
import { App } from './App';
import './ds/theme.css';
import { paint } from './shell/theme';

paint();

async function chooseSession(): Promise<Session> {
  if (isTauri()) return tauriSession;
  if (import.meta.env.DEV) return (await import('./api/browser')).browserSession;
  throw new Error('VyrnCore Commerce funziona solo nell’applicazione desktop.');
}

const queries = new QueryClient({
  defaultOptions: { queries: { retry: false, refetchOnWindowFocus: false } },
});

chooseSession().then((session) =>
  createRoot(document.getElementById('root')!).render(
    <StrictMode>
      <QueryClientProvider client={queries}>
        <App session={session} />
      </QueryClientProvider>
    </StrictMode>,
  ),
);
