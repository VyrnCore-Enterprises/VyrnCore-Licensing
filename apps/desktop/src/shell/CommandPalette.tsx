import { useQuery } from '@tanstack/react-query';
import { Boxes, type LucideIcon, Users } from 'lucide-react';
import { useEffect, useRef, useState } from 'react';
import { useNavigate } from 'react-router';
import { useApp } from '../api/client';
import type { Destination } from './navigation';

interface Result {
  to: string;
  label: string;
  detail?: string;
  icon: LucideIcon;
}

/** Customers and products matching the text, as far as the user may read them. */
function useRecords(text: string): Result[] {
  const { api, can } = useApp();
  const find = <T,>(key: string, permission: string) => ({
    queryKey: ['search', key, text],
    queryFn: () => api<T[]>('GET', `/${key}?q=${encodeURIComponent(text)}&limit=5`),
    enabled: text.length >= 2 && can(permission),
  });
  const customers = useQuery(find<{ id: string; name: string; email: string }>('customers', 'customers.read'));
  const products = useQuery(find<{ id: string; name: string; sku: string }>('products', 'catalog.read'));
  if (text.length < 2) return [];
  return [
    ...(customers.data ?? []).slice(0, 5).map((c) => ({ to: `/customers/${c.id}`, label: c.name, detail: c.email || 'Cliente', icon: Users })),
    ...(products.data ?? []).slice(0, 5).map((p) => ({ to: `/catalog/${p.id}`, label: p.name, detail: p.sku, icon: Boxes })),
  ];
}

/** Ctrl+K: type where to go, or whom to look for. */
export function CommandPalette({ destinations, onClose }: { destinations: Destination[]; onClose: () => void }) {
  const [text, setText] = useState('');
  const [selected, setSelected] = useState(0);
  const navigate = useNavigate();
  const input = useRef<HTMLInputElement>(null);
  useEffect(() => input.current?.focus(), []);
  const query = text.trim();
  const records = useRecords(query);
  const matches: Result[] = [...destinations.filter((d) => d.label.toLowerCase().includes(query.toLowerCase())), ...records];
  const go = (destination?: Result) => {
    if (!destination) return;
    navigate(destination.to);
    onClose();
  };

  return (
    <div className="fixed inset-0 z-40 bg-black/60 p-4 pt-[12vh]" onMouseDown={onClose}>
      <div role="dialog" aria-modal="true" aria-label="Vai a" className="arrive mx-auto max-w-md overflow-hidden rounded-lg border border-line bg-surface shadow-2xl" onMouseDown={(e) => e.stopPropagation()}>
        <input
          ref={input}
          aria-label="Cerca sezioni, clienti e prodotti"
          placeholder="Cerca sezioni, clienti, prodotti…"
          value={text}
          className="w-full border-b border-line bg-transparent px-4 py-3 outline-none"
          onChange={(e) => {
            setText(e.target.value);
            setSelected(0);
          }}
          onKeyDown={(e) => {
            if (e.key === 'Escape') onClose();
            if (e.key === 'Enter') go(matches[selected]);
            if (e.key === 'ArrowDown') {
              e.preventDefault();
              setSelected((i) => Math.min(i + 1, matches.length - 1));
            }
            if (e.key === 'ArrowUp') {
              e.preventDefault();
              setSelected((i) => Math.max(i - 1, 0));
            }
          }}
        />
        <ul className="max-h-80 overflow-auto p-1.5">
          {matches.map((d, i) => (
            <li key={d.to}>
              <button type="button" onMouseEnter={() => setSelected(i)} onClick={() => go(d)} className={`flex w-full items-center gap-3 rounded-md px-3 py-2 text-left text-sm ${i === selected ? 'bg-raised' : ''}`}>
                <d.icon size={17} aria-hidden className="text-muted" />
                <span className="truncate">{d.label}</span>
                {d.detail && <span className="ml-auto truncate text-xs text-muted">{d.detail}</span>}
              </button>
            </li>
          ))}
          {matches.length === 0 && <li className="px-3 py-2 text-sm text-muted">Nessun risultato.</li>}
        </ul>
      </div>
    </div>
  );
}
