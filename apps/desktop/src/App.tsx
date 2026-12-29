import { useQuery, useQueryClient } from '@tanstack/react-query';
import { HashRouter, Navigate, Route, Routes } from 'react-router';
import { useMemo, useState } from 'react';
import { ApiError, AppContext, type Me, call, describe } from './api/client';
import type { Session } from './api/session';
import { Alert, Button } from './ds';
import { Shell } from './shell/Shell';
import { Toasts } from './shell/Toasts';
import { Centered, Login } from './shell/Welcome';
import { Account } from './pages/Account';
import { Catalog } from './pages/Catalog';
import { ContractDetail, Contracts } from './pages/Contracts';
import { Integrations } from './pages/Integrations';
import { LicenseDetail, Licenses } from './pages/Licenses';
import { Payments } from './pages/Payments';
import { Reports } from './pages/Reports';
import { SubscriptionDetail, Subscriptions } from './pages/Subscriptions';
import { CustomerDetail, Customers } from './pages/Customers';
import { Dashboard } from './pages/Dashboard';
import { OrderNew } from './pages/OrderNew';
import { OrderDetail, Orders } from './pages/Orders';
import { Pricing } from './pages/Pricing';
import { ProductDetail } from './pages/ProductDetail';
import { SettingsPage } from './pages/Settings';

export function App({ session: raw }: { session: Session }) {
  const client = useQueryClient();
  const [expired, setExpired] = useState(false);
  // An expired token ends the session: better the sign-in page than every screen failing.
  const session = useMemo<Session>(
    () => ({
      ...raw,
      request: async (...args) => {
        const response = await raw.request(...args);
        if (response.status === 401) {
          await raw.signOut();
          setExpired(true);
          client.clear();
          client.setQueryData(['signed-in'], false);
        }
        return response;
      },
    }),
    [raw, client],
  );
  const signedIn = useQuery({ queryKey: ['signed-in'], queryFn: () => session.isSignedIn() });
  const me = useQuery({
    queryKey: ['me'],
    queryFn: () => call<Me>(session, 'GET', '/me'),
    enabled: signedIn.data === true,
  });

  async function signOut() {
    await session.signOut();
    client.clear();
    await signedIn.refetch();
  }

  if (signedIn.isPending || (signedIn.data && me.isPending)) {
    return <p className="p-10 text-sm text-muted">Caricamento…</p>;
  }
  if (!signedIn.data) {
    return (
      <Login
        session={session}
        onSignedIn={() => {
          setExpired(false);
          signedIn.refetch();
        }}
        error={expired ? new ApiError(401, 'unauthorized', '') : signedIn.error}
      />
    );
  }
  if (me.error || !me.data) {
    return (
      <Centered>
        <Alert>{describe(me.error)}</Alert>
        <div className="mt-4 flex gap-2">
          <Button onClick={() => me.refetch()}>Riprova</Button>
          <Button variant="secondary" onClick={signOut}>Esci</Button>
        </div>
      </Centered>
    );
  }

  return (
    <AppContext.Provider value={{ session, me: me.data }}>
      <HashRouter>
        <Toasts>
          <Shell onSignOut={signOut}>
            <Routes>
              <Route path="/dashboard" element={<Dashboard />} />
              <Route path="/catalog" element={<Catalog />} />
              <Route path="/catalog/:id" element={<ProductDetail />} />
              <Route path="/pricing" element={<Pricing />} />
              <Route path="/customers" element={<Customers />} />
              <Route path="/customers/:id" element={<CustomerDetail />} />
              <Route path="/orders" element={<Orders />} />
              <Route path="/orders/new" element={<OrderNew />} />
              <Route path="/orders/:id" element={<OrderDetail />} />
              <Route path="/licenses" element={<Licenses />} />
              <Route path="/licenses/:id" element={<LicenseDetail />} />
              <Route path="/subscriptions" element={<Subscriptions />} />
              <Route path="/subscriptions/:id" element={<SubscriptionDetail />} />
              <Route path="/payments" element={<Payments />} />
              <Route path="/contracts" element={<Contracts />} />
              <Route path="/contracts/:id" element={<ContractDetail />} />
              <Route path="/reports" element={<Reports />} />
              <Route path="/integrations" element={<Integrations />} />
              <Route path="/account" element={<Account />} />
              <Route path="/settings" element={<SettingsPage />} />
              <Route
                path="*"
                element={<Navigate to={me.data.permissions.includes('reports.read') ? '/dashboard' : '/account'} replace />}
              />
            </Routes>
          </Shell>
        </Toasts>
      </HashRouter>
    </AppContext.Provider>
  );
}
