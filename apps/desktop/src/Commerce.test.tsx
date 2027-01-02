import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
import { cleanup, render, renderHook, screen, waitFor } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { afterEach, describe, expect, it } from 'vitest';
import type { Session } from './api/session';
import { App } from './App';
import { trimZeros } from './api/commerce';
import { cell } from './pages/Reports';
import { ConfirmButton, useAttemptKey } from './ds/actions';
import { lastMonths } from './pages/MonthlyChart';

const me = (permissions: string[]) => ({ id: '1', subject: 's', display_name: 'Ada', email: 'a@example.test', roles: ['x'], permissions });
const customer = { id: 'c1', kind: 'company', name: 'Cliente', email: '', vat_number: '', status: 'active' };
const plan = {
  id: 'p1', product_id: 'x', product_name: 'App', name: 'Base', billing: 'one_time', interval_count: 1,
  trial_days: 0, customer_id: null, active: true, prices: [{ currency: 'EUR', amount: '10.0000' }],
};
const totals = { subtotal: '10', discount_total: '0', tax_total: '2.2', total: '12.2', items: [] };

function open(hash: string, permissions: string[], keys: (string | undefined)[] = [], many = false) {
  const session: Session = {
    isSignedIn: async () => true,
    signIn: async () => {},
    signOut: async () => {},
    saveFile: async () => 'salvato',
    request: async (method, path, _body, key) => {
      if (path === '/admin/v1/me') return { status: 200, body: me(permissions) };
      if (path === '/admin/v1/orders' && method === 'POST') {
        keys.push(key);
        // The first answer is lost, as with a dropped connection.
        return { status: 503, body: { code: 'identity_unavailable' } };
      }
      if (path === '/admin/v1/orders/quote') return { status: 200, body: totals };
      if (path.startsWith('/admin/v1/customers?q=&limit=50')) {
        // A full first page, then the one customer left over.
        const rows = path.endsWith('offset=0') ? Array.from({ length: 50 }, (_, i) => ({ ...customer, id: `c${i}`, name: `Cliente ${i}` })) : [{ ...customer, id: 'c50', name: 'Ultimo' }];
        return { status: 200, body: rows };
      }
      if (path.startsWith('/admin/v1/customers?limit=50')) {
        // The picker: a full first page, and one record that only a search finds.
        if (path.endsWith('q=')) return { status: 200, body: many ? Array.from({ length: 50 }, (_, i) => ({ ...customer, id: `m${i}`, name: `Primo ${i}` })) : [customer] };
        return { status: 200, body: [{ ...customer, id: 'far', name: 'Lontano' }] };
      }
      if (path.startsWith('/admin/v1/customers')) return { status: 200, body: [customer] };
      if (path.startsWith('/admin/v1/plans')) return { status: 200, body: [plan] };
      return { status: 200, body: [] };
    },
  };
  window.location.hash = hash;
  render(
    <QueryClientProvider client={new QueryClient({ defaultOptions: { queries: { retry: false } } })}>
      <App session={session} />
    </QueryClientProvider>,
  );
}

afterEach(cleanup);

describe('commerce screens', () => {
  it('searches for a customer beyond the first matches and keeps the choice', async () => {
    open('#/orders/new', ['customers.read', 'pricing.read', 'orders.write'], [], true);
    const user = userEvent.setup();
    await user.type(await screen.findByLabelText('Cerca: Cliente'), 'lon');
    await screen.findByRole('option', { name: 'Lontano' });
    await user.selectOptions(screen.getByLabelText('Cliente'), 'far');
    await user.clear(screen.getByLabelText('Cerca: Cliente'));
    await screen.findByRole('option', { name: 'Primo 0' });
    expect((screen.getByLabelText('Cliente') as HTMLSelectElement).value).toBe('far');
  });

  it('reuses the idempotency key on retry and changes it with the order', async () => {
    const keys: (string | undefined)[] = [];
    open('#/orders/new', ['customers.read', 'pricing.read', 'orders.write'], keys);
    const user = userEvent.setup();
    await screen.findByRole('option', { name: 'Cliente' });
    await screen.findByRole('option', { name: /App — Base/ });
    await user.selectOptions(screen.getByLabelText('Cliente'), 'c1');
    await user.selectOptions(screen.getByLabelText('Piano, riga 1'), 'p1');

    const submit = async () => {
      await user.click(screen.getByRole('button', { name: 'Calcola totali' }));
      const create = await screen.findByRole('button', { name: 'Crea ordine' });
      const before = keys.length;
      await user.click(create);
      await waitFor(() => expect(keys.length).toBe(before + 1));
    };
    await submit();
    await submit();
    await user.clear(screen.getByLabelText('Quantità'));
    await user.type(screen.getByLabelText('Quantità'), '2');
    await submit();

    expect(keys[0]).toBeTruthy();
    expect(keys[1]).toBe(keys[0]);
    expect(keys[2]).not.toBe(keys[0]);
  });

  it('loads a long list a page at a time', async () => {
    open('#/customers', ['customers.read']);
    const user = userEvent.setup();
    await user.click(await screen.findByRole('button', { name: 'Carica altri' }));
    expect(await screen.findByRole('link', { name: 'Ultimo' })).toBeTruthy();
    expect(screen.queryByRole('button', { name: 'Carica altri' })).toBeNull();
  });

  it('hides modules and write controls the user may not use', async () => {
    open('#/catalog', ['catalog.read']);
    expect(await screen.findByText('Nessun prodotto.')).toBeTruthy();
    expect(screen.queryByText('Nuovo prodotto')).toBeNull();
    expect(screen.queryByRole('link', { name: 'Ordini' })).toBeNull();
  });

  it('builds a 12 month axis across a year boundary in Rome time', () => {
    const months = lastMonths(new Date('2026-12-31T23:30:00Z'));
    expect(months).toHaveLength(12);
    expect(months[0]).toBe('2026-02');
    expect(months[11]).toBe('2027-01');
  });
});

describe('payment and licence safety', () => {
  it('keeps the key for a retry and renews it after success', () => {
    const { result } = renderHook(() => useAttemptKey());
    const first = result.current.keyFor({ amount: '10' });
    expect(result.current.keyFor({ amount: '10' })).toBe(first);
    expect(result.current.keyFor({ amount: '11' })).not.toBe(first);
    const second = result.current.keyFor({ amount: '10' });
    result.current.done();
    expect(result.current.keyFor({ amount: '10' })).not.toBe(second);
  });

  it('asks twice before an action that cannot be undone', async () => {
    let revoked = 0;
    render(<ConfirmButton confirm="Conferma revoca" onConfirm={() => revoked++}>Revoca</ConfirmButton>);
    const user = userEvent.setup();
    await user.click(screen.getByRole('button', { name: 'Revoca' }));
    expect(revoked).toBe(0);
    await user.click(screen.getByRole('button', { name: 'Conferma revoca' }));
    expect(revoked).toBe(1);
  });
});

describe('report cells', () => {
  it('formats money and dates without changing text', () => {
    expect(cell('-12.5000', 'money', 'EUR')).toMatch(/^-12,50/);
    expect(cell('2030-01-31', 'date', 'EUR')).toBe('31/01/2030');
    expect(cell('=1+1', 'text', 'EUR')).toBe('=1+1');
  });
});

it('shows server decimals as a person would type them', () => {
  expect(['22.0000', '1200.5000', '0.0000', '100', '10.05'].map(trimZeros)).toEqual(['22', '1200.5', '0', '100', '10.05']);
});
