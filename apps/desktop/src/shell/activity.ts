import { useQuery } from '@tanstack/react-query';
import { useCallback, useEffect, useRef, useState } from 'react';
import { type OrderSummary, money } from '../api/commerce';
import { useApp } from '../api/client';
import type { Payment } from '../api/engine';
import { useToast } from './Toasts';

export interface Notice {
  id: string;
  title: string;
  text: string;
  to: string;
  read: boolean;
}

const EVERY = 60_000;

/** What changed on the server since the application was opened: orders and payments. */
export function useActivity() {
  const { api, can, session } = useApp();
  const toast = useToast();
  const [notices, setNotices] = useState<Notice[]>([]);
  // Only what appears after the first answer is news.
  const seen = useRef<{ orders?: Set<string>; payments?: Set<string> }>({});
  const options = { refetchInterval: EVERY, refetchIntervalInBackground: true };
  const orders = useQuery({
    queryKey: ['activity', 'orders'],
    queryFn: () => api<OrderSummary[]>('GET', '/orders?status='),
    enabled: can('orders.read'),
    ...options,
  });
  const payments = useQuery({
    queryKey: ['activity', 'payments'],
    queryFn: () => api<Payment[]>('GET', '/payments?status='),
    enabled: can('payments.read'),
    ...options,
  });

  const publish = useCallback(
    (news: Notice[]) => {
      if (news.length === 0) return;
      setNotices((all) => [...news, ...all].slice(0, 30));
      const title = news.length === 1 ? news[0].title : `${news.length} novità in Commerce`;
      const body = news.length === 1 ? news[0].text : news.map((n) => n.title).slice(0, 3).join(', ');
      toast(`${title}: ${body}`, 'info');
      // The window says it itself when it is in front.
      if (!document.hasFocus()) void session.desktop?.notify(title, body);
    },
    [session, toast],
  );

  useEffect(() => {
    if (!orders.data) return;
    const before = seen.current.orders;
    seen.current.orders = new Set(orders.data.map((o) => o.id));
    if (!before) return;
    publish(
      orders.data
        .filter((o) => !before.has(o.id))
        .map((o) => ({
          id: `order-${o.id}`,
          title: `Nuovo ordine ${o.number}`,
          text: `${o.billing_name}, ${money(o.total, o.currency)}`,
          to: `/orders/${o.id}`,
          read: false,
        })),
    );
  }, [orders.data, publish]);

  useEffect(() => {
    if (!payments.data) return;
    const key = (p: Payment) => `${p.id}:${p.status}`;
    const before = seen.current.payments;
    seen.current.payments = new Set(payments.data.map(key));
    if (!before) return;
    publish(
      payments.data
        .filter((p) => p.status !== 'pending' && !before.has(key(p)))
        .map((p) => ({
          id: `payment-${key(p)}`,
          title: p.status === 'succeeded' ? 'Pagamento incassato' : 'Pagamento fallito',
          text: `Ordine ${p.order_number}, ${money(p.amount, p.currency)}`,
          to: `/orders/${p.order_id}`,
          read: false,
        })),
    );
  }, [payments.data, publish]);

  return {
    notices,
    unread: notices.filter((n) => !n.read).length,
    markRead: () => setNotices((all) => all.map((n) => ({ ...n, read: true }))),
  };
}
