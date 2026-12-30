import { useQuery } from '@tanstack/react-query';
import { Bell, LogOut, Monitor, Moon, Plus, Search, Sun } from 'lucide-react';
import { type ReactNode, useEffect, useState } from 'react';
import { Link, NavLink, useLocation } from 'react-router';
import { useApp } from '../api/client';
import { useActivity } from './activity';
import { CommandPalette } from './CommandPalette';
import { sections } from './navigation';
import { themes, useTheme } from './theme';
import { UpdateButton } from './Update';

export function Shell({ onSignOut, children }: { onSignOut: () => void; children: ReactNode }) {
  const { me, can, session } = useApp();
  const [searching, setSearching] = useState(false);
  const [bell, setBell] = useState(false);
  const activity = useActivity();
  const [theme, setTheme] = useTheme(session);
  const ThemeIcon = { system: Monitor, light: Sun, dark: Moon }[theme];
  const nextTheme = themes[(themes.findIndex(([t]) => t === theme) + 1) % themes.length];
  const { pathname } = useLocation();
  const server = useQuery({
    queryKey: ['server'],
    queryFn: () => session.desktop!.serverReachable(),
    enabled: session.desktop !== undefined,
    refetchInterval: 30_000,
  });
  const visible = sections
    .map((s) => ({ ...s, items: s.items.filter((i) => !i.permission || can(i.permission)) }))
    .filter((s) => s.items.length > 0);

  useEffect(() => {
    const open = (event: KeyboardEvent) => {
      if ((event.ctrlKey || event.metaKey) && event.key.toLowerCase() === 'k') {
        event.preventDefault();
        setSearching(true);
      }
    };
    window.addEventListener('keydown', open);
    return () => window.removeEventListener('keydown', open);
  }, []);
  useEffect(() => setBell(false), [pathname]);

  return (
    <div className="grid h-screen grid-cols-[4.25rem_1fr] lg:grid-cols-[15.5rem_1fr]">
      <aside className="flex min-h-0 flex-col border-r border-line bg-rail">
        <Link to="/dashboard" aria-label="VyrnCore Commerce" className="flex items-center gap-3 px-4 py-4">
          <img src="/icon.svg" alt="" className="size-9 shrink-0" />
          <span className="hidden leading-tight lg:block">
            <span className="block text-sm font-semibold">VyrnCore</span>
            <span className="block text-xs text-muted">Commerce</span>
          </span>
        </Link>
        <nav aria-label="Principale" className="min-h-0 flex-1 overflow-y-auto px-2.5 pb-3">
          {visible.map((section, i) => (
            <div key={section.title ?? i} className="mb-3">
              {section.title && <p className="hidden px-2.5 py-1.5 text-xs font-semibold text-muted lg:block">{section.title}</p>}
              {section.items.map(({ label, icon: Icon, to }) => (
                <NavLink
                  key={to}
                  to={to}
                  title={label}
                  className={({ isActive }) =>
                    `relative flex items-center gap-3 rounded-md px-2.5 py-2 text-sm transition-colors ${
                      isActive
                        ? 'bg-raised font-semibold text-text before:absolute before:inset-y-1.5 before:-left-2.5 before:w-[3px] before:rounded-r before:bg-cyan'
                        : 'text-muted hover:bg-raised/60 hover:text-text'
                    }`
                  }
                >
                  <Icon size={18} aria-hidden className="shrink-0" />
                  <span className="sr-only lg:not-sr-only">{label}</span>
                </NavLink>
              ))}
            </div>
          ))}
        </nav>
        <div className="border-t border-line p-2.5">
          <Link to="/account" title="Il mio account" className="flex items-center gap-3 rounded-md px-1.5 py-1.5 hover:bg-raised">
            <span aria-hidden className="grid size-8 shrink-0 place-items-center rounded-full bg-raised text-sm font-semibold">{me.display_name.slice(0, 1).toUpperCase()}</span>
            <span className="sr-only min-w-0 lg:not-sr-only">
              <span className="block truncate text-sm">{me.display_name}</span>
              <span className="block text-xs text-muted">Il mio account</span>
            </span>
          </Link>
          <button type="button" onClick={onSignOut} title="Esci" className="mt-1 flex w-full items-center gap-3 rounded-md px-2.5 py-2 text-sm text-muted hover:bg-raised hover:text-text">
            <LogOut size={17} aria-hidden />
            <span className="sr-only lg:not-sr-only">Esci</span>
          </button>
        </div>
      </aside>

      <div className="flex min-h-0 min-w-0 flex-col">
        <header className="flex items-center gap-3 border-b border-line px-6 py-2.5 lg:px-8">
          <button type="button" onClick={() => setSearching(true)} className="flex w-72 max-w-full items-center gap-2 rounded-md border border-line bg-surface px-3 py-1.5 text-sm text-muted hover:border-muted/60">
            <Search size={16} aria-hidden />
            <span className="flex-1 text-left">Vai a…</span>
            <kbd className="rounded border border-line px-1.5 text-xs">Ctrl K</kbd>
          </button>
          <span className="flex-1" />
          {session.desktop && server.data !== undefined && (
            <span className="flex items-center gap-2 text-xs text-muted">
              <span aria-hidden className={`size-2 rounded-full ${server.data ? 'bg-success' : 'bg-danger'}`} />
              {server.data ? 'Server collegato' : 'Server non raggiungibile'}
            </span>
          )}
          <UpdateButton />
          <button type="button" title={`Aspetto: ${themes.find(([t]) => t === theme)![1]}. Clic per: ${nextTheme[1]}`} aria-label="Cambia aspetto" onClick={() => setTheme(nextTheme[0])} className="grid size-9 place-items-center rounded-md border border-line hover:bg-raised">
            <ThemeIcon size={17} aria-hidden />
          </button>
          {/* The orders pages have their own button: two side by side would only confuse. */}
          {can('orders.write') && !['/orders', '/orders/new'].includes(pathname) && (
            <Link to="/orders/new" className="inline-flex items-center gap-1.5 rounded-md bg-accent-strong px-3 py-1.5 text-sm font-semibold text-white hover:bg-accent">
              <Plus size={16} aria-hidden />
              Crea ordine
            </Link>
          )}
          <div className="relative">
            <button
              type="button"
              aria-label={activity.unread ? `Notifiche, ${activity.unread} da leggere` : 'Notifiche'}
              aria-expanded={bell}
              onClick={() => {
                setBell(!bell);
                if (bell) activity.markRead();
              }}
              className="relative grid size-9 place-items-center rounded-md border border-line hover:bg-raised"
            >
              <Bell size={17} aria-hidden />
              {activity.unread > 0 && <span aria-hidden className="absolute -top-1.5 -right-1.5 min-w-4 rounded-full bg-cyan px-1 text-[10px] font-bold text-ink">{activity.unread}</span>}
            </button>
            {bell && (
              <div className="arrive absolute right-0 z-30 mt-2 w-80 rounded-lg border border-line bg-surface shadow-2xl">
                <p className="border-b border-line px-4 py-2.5 text-sm font-semibold">Notifiche</p>
                <ul className="max-h-96 overflow-auto">
                  {activity.notices.map((n) => (
                    <li key={n.id}>
                      <Link to={n.to} onClick={activity.markRead} className="block border-b border-line px-4 py-2.5 text-sm last:border-0 hover:bg-raised">
                        <span className={n.read ? '' : 'font-semibold'}>{n.title}</span>
                        <span className="block text-muted">{n.text}</span>
                      </Link>
                    </li>
                  ))}
                  {activity.notices.length === 0 && <li className="px-4 py-6 text-center text-sm text-muted">Qui compaiono i nuovi ordini e pagamenti.</li>}
                </ul>
              </div>
            )}
          </div>
        </header>
        <main className="min-h-0 flex-1 overflow-y-auto px-6 py-6 lg:px-8">
          <div className="mx-auto max-w-[80rem]">{children}</div>
        </main>
      </div>
      {searching && <CommandPalette destinations={visible.flatMap((s) => s.items)} onClose={() => setSearching(false)} />}
    </div>
  );
}
