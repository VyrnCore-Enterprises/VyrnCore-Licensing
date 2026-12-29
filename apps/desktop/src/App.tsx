import { useQuery, useQueryClient } from '@tanstack/react-query';
import {
  BarChart3, Boxes, ClipboardList, CreditCard, FileSignature, KeyRound, LayoutDashboard,
  LogOut, Plug, Repeat, Settings as SettingsIcon, Tags, UserRound, Users,
} from 'lucide-react';
import { useState } from 'react';
import { HashRouter, NavLink, Navigate, Route, Routes } from 'react-router';
import { AppContext, type Me, call, describe } from './api/client';
import type { Session } from './api/session';
import { Alert, Button, Card } from './ds';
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

const navigation = [
  { label: 'Dashboard', icon: LayoutDashboard, to: '/dashboard', permission: 'reports.read' },
  { label: 'Catalogo', icon: Boxes, to: '/catalog', permission: 'catalog.read' },
  { label: 'Prezzi e piani', icon: Tags, to: '/pricing', permission: 'pricing.read' },
  { label: 'Licenze', icon: KeyRound, to: '/licenses', permission: 'licenses.read' },
  { label: 'Abbonamenti', icon: Repeat, to: '/subscriptions', permission: 'subscriptions.read' },
  { label: 'Ordini', icon: ClipboardList, to: '/orders', permission: 'orders.read' },
  { label: 'Pagamenti', icon: CreditCard, to: '/payments', permission: 'payments.read' },
  { label: 'Clienti', icon: Users, to: '/customers', permission: 'customers.read' },
  { label: 'Contratti', icon: FileSignature, to: '/contracts', permission: 'contracts.read' },
  { label: 'Report', icon: BarChart3, to: '/reports', permission: 'reports.read' },
  { label: 'Integrazioni', icon: Plug, to: '/integrations', permission: 'settings.read' },
  { label: 'Impostazioni', icon: SettingsIcon, to: '/settings' },
  { label: 'Il mio account', icon: UserRound, to: '/account' },
];

export function App({ session }: { session: Session }) {
  const client = useQueryClient();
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
    return <Login session={session} onSignedIn={() => signedIn.refetch()} error={signedIn.error} />;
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
        <div className="grid min-h-screen grid-cols-[4rem_1fr] lg:grid-cols-[15rem_1fr]">
          <nav aria-label="Principale" className="flex flex-col gap-1 border-r border-line bg-surface p-3">
            <p className="mb-4 hidden px-2 text-sm font-semibold tracking-wide lg:block">
              VyrnCore <span className="text-cyan">Commerce</span>
            </p>
            {navigation
              .filter((item) => !item.permission || me.data.permissions.includes(item.permission))
              .map(({ label, icon: Icon, to }) => (
                <NavLink
                  key={label}
                  to={to}
                  title={label}
                  className={({ isActive }) =>
                    `flex items-center gap-3 rounded-lg px-2.5 py-2 text-sm transition-colors ${
                      isActive ? 'bg-accent/15 text-cyan' : 'text-text hover:bg-raised'
                    }`
                  }
                >
                  <Icon size={18} aria-hidden />
                  <span className="sr-only lg:not-sr-only">{label}</span>
                </NavLink>
              ))}
            <Button variant="secondary" className="mt-auto" onClick={signOut} title="Esci">
              <LogOut size={16} aria-hidden />
              <span className="sr-only lg:not-sr-only">Esci</span>
            </Button>
          </nav>
          <main className="min-w-0 p-6 lg:p-10">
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
          </main>
        </div>
      </HashRouter>
    </AppContext.Provider>
  );
}

function Centered({ children }: { children: React.ReactNode }) {
  return (
    <main className="grid min-h-screen place-items-center p-6">
      <div className="w-full max-w-sm">{children}</div>
    </main>
  );
}

function Login({ session, onSignedIn, error }: { session: Session; onSignedIn: () => void; error: unknown }) {
  const [busy, setBusy] = useState(false);
  const [failure, setFailure] = useState<unknown>(error);

  async function signIn() {
    setBusy(true);
    setFailure(null);
    try {
      await session.signIn();
      onSignedIn();
    } catch (e) {
      setFailure(e);
    } finally {
      setBusy(false);
    }
  }

  return (
    <Centered>
      <Card>
        <h1 className="text-xl font-semibold">
          VyrnCore <span className="text-cyan">Commerce</span>
        </h1>
        <p className="mt-1 mb-5 text-sm text-muted">Gestionale riservato al personale autorizzato.</p>
        {failure ? <div className="mb-4"><Alert>{describe(failure)}</Alert></div> : null}
        <Button className="w-full" onClick={signIn} disabled={busy}>
          {busy ? 'Completa l’accesso nel browser…' : 'Accedi con VyrnCore Identity'}
        </Button>
      </Card>
    </Centered>
  );
}
