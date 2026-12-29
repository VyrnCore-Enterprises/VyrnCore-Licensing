import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
import { cleanup, render, screen } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { afterEach, describe, expect, it, vi } from 'vitest';
import type { Session } from './api/session';
import { App } from './App';

const settings = { legal_name: 'Esempio', vat_number: '', default_currency: 'EUR', default_vat_rate: '22.0000', version: 1 };

function fakeSession(permissions: string[], overrides: Partial<Session> = {}): Session {
  const me = { id: '1', subject: 's', display_name: 'Ada', email: 'a@example.test', roles: ['x'], permissions };
  return {
    isSignedIn: async () => true,
    signIn: async () => {},
    signOut: async () => {},
    saveFile: vi.fn(async () => 'salvato'),
    request: vi.fn(async (method: string, path: string) => {
      if (path === '/admin/v1/me') return { status: 200, body: me };
      if (path === '/admin/v1/settings' && method === 'GET') return { status: 200, body: settings };
      if (path === '/admin/v1/settings') return { status: 409, body: { code: 'stale_version' } };
      return { status: 200, body: [] };
    }),
    ...overrides,
  };
}

function open(session: Session) {
  window.location.hash = '#/settings';
  render(
    <QueryClientProvider client={new QueryClient({ defaultOptions: { queries: { retry: false } } })}>
      <App session={session} />
    </QueryClientProvider>,
  );
}

afterEach(cleanup);

describe('App', () => {
  it('asks signed-out users to sign in', async () => {
    open(fakeSession([], { isSignedIn: async () => false }));
    expect(await screen.findByRole('button', { name: /Accedi/ })).toBeTruthy();
  });

  it('shows a read-only user no write controls and no restricted tabs', async () => {
    open(fakeSession(['settings.read']));
    expect(await screen.findByText('Sola lettura.')).toBeTruthy();
    expect(screen.queryByRole('button', { name: 'Salva' })).toBeNull();
    expect(screen.queryByRole('tab', { name: 'Audit log' })).toBeNull();
    expect(screen.queryByRole('tab', { name: 'Utenti e ruoli' })).toBeNull();
  });

  it('explains a concurrent-edit conflict', async () => {
    open(fakeSession(['settings.read', 'settings.write']));
    await userEvent.click(await screen.findByRole('button', { name: 'Salva' }));
    expect((await screen.findByRole('alert')).textContent).toContain('modificati da un altro utente');
  });

  it('explains how to get an unprovisioned account enabled', async () => {
    open(fakeSession([], {
      request: async () => ({ status: 403, body: { code: 'identity_not_provisioned', message: 'subject abc' } }),
    }));
    expect((await screen.findByRole('alert')).textContent).toContain('subject abc');
  });

  it('returns to the sign-in page when the session has expired', async () => {
    const signOut = vi.fn(async () => {});
    open(fakeSession([], { signOut, request: async () => ({ status: 401, body: { code: 'unauthorized' } }) }));
    expect(await screen.findByRole('button', { name: /Accedi/ })).toBeTruthy();
    expect(screen.getByRole('alert').textContent).toContain('sessione è scaduta');
    expect(signOut).toHaveBeenCalled();
  });
});
