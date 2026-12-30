import { useState } from 'react';
import { Link, useParams, useSearchParams } from 'react-router';
import { describe, useApp } from '../api/client';
import { type Order, type OrderSummary, type Totals, labels, money, percent } from '../api/commerce';
import { useGet, usePages, useSend } from '../api/hooks';
import { Alert, OrderBadge, Button, Card, PageHeader, Table, Empty } from '../ds';
import { Loaded, SelectInput, TextInput, Paged, SearchInput, Toolbar } from '../ds/forms';
import { OrderPayments } from './Payments';

export function Orders() {
  const { can } = useApp();
  // In the address, so the dashboard can link to a filtered list and "back" keeps the filter.
  const [params, setParams] = useSearchParams();
  const status = params.get('status') ?? '';
  const setStatus = (value: string) => setParams(value ? { status: value } : {}, { replace: true });
  const [q, setQ] = useState('');
  const orders = usePages<OrderSummary>(`/orders?status=${status}&q=${encodeURIComponent(q)}`);
  return (
    <>
      <PageHeader
        title="Ordini"
        actions={
          can('orders.write') && (
            <Link to="/orders/new" className="rounded-md bg-accent-strong px-3.5 py-2 text-sm font-semibold text-white hover:bg-accent">
              Nuovo ordine
            </Link>
          )
        }
      />
      <div className="space-y-4">
        <Card>
          <Toolbar>
            <SearchInput label="Cerca per numero o cliente" value={q} onChange={setQ} />
            <SelectInput label="Filtra per stato" value={status} onChange={setStatus} options={[['', 'Tutti'], ...['pending', 'confirmed', 'fulfilled', 'cancelled'].map((s): [string, string] => [s, labels[s]])]} />
          </Toolbar>
          <div>
            <Paged query={orders}>
              {(rows) => (
                <>
                  <Table headers={['Numero', 'Data', 'Cliente', 'Stato', 'Totale']} numeric={['Totale']}>
                    {rows.map((o) => (
                      <tr key={o.id}>
                        <td className="whitespace-nowrap"><Link className="text-cyan hover:underline" to={`/orders/${o.id}`}>{o.number}</Link></td>
                        <td>{new Date(o.created_at).toLocaleDateString('it-IT')}</td>
                        <td>{o.billing_name}</td>
                        <td><OrderBadge status={o.status} /></td>
                        <td className="text-right tabular-nums">{money(o.total, o.currency)}</td>
                      </tr>
                    ))}
                  </Table>
                  {rows.length === 0 && <Empty>Nessun ordine.</Empty>}
                </>
              )}
            </Paged>
          </div>
        </Card>
      </div>
    </>
  );
}

export function OrderTotals({ totals, currency }: { totals: Totals; currency: string }) {
  const summary: [string, string][] = [
    ['Imponibile lordo', totals.subtotal],
    ['Sconto', totals.discount_total],
    ['IVA', totals.tax_total],
    ['Totale', totals.total],
  ];
  return (
    <>
      <Table headers={['Descrizione', 'Qtà', 'Prezzo', 'Sconto', 'IVA', 'Totale riga']}>
        {totals.items.map((line, i) => (
          <tr key={i}>
            <td>{line.description}</td>
            <td className="tabular-nums">{line.quantity}</td>
            <td className="tabular-nums">{money(line.unit_price, currency)}</td>
            <td className="tabular-nums">{money(line.discount, currency)}</td>
            <td className="tabular-nums">{money(line.tax, currency)} ({percent(line.vat_rate)})</td>
            <td className="tabular-nums">{money(line.total, currency)}</td>
          </tr>
        ))}
      </Table>
      <dl className="mt-4 ml-auto w-64 space-y-1 text-sm">
        {summary.map(([label, value]) => (
          <div key={label} className="flex justify-between last:border-t last:border-line last:pt-1 last:font-semibold">
            <dt>{label}</dt>
            <dd className="tabular-nums">{money(value, currency)}</dd>
          </div>
        ))}
      </dl>
    </>
  );
}

const actions: Record<string, [string, string][]> = {
  pending: [['confirmed', 'Conferma'], ['cancelled', 'Annulla ordine']],
  confirmed: [['fulfilled', 'Segna evaso'], ['cancelled', 'Annulla ordine']],
};

export function OrderDetail() {
  const { id = '' } = useParams();
  const { can } = useApp();
  const order = useGet<Order>(`/orders/${id}`);
  const send = useSend();
  const [note, setNote] = useState('');

  return (
    <Loaded query={order}>
      {(o) => (
        <>
          <PageHeader back={{ to: '/orders', label: 'Ordini' }} title={o.number} description={`${o.billing_name}${o.billing_vat ? ` · ${o.billing_vat}` : ''}`} />
          <div className="space-y-4">
            <Card>
              <div className="mb-4 flex flex-wrap items-center gap-3 text-sm">
                <OrderBadge status={o.status} />
                <span className="text-muted">Pagamento: {labels[o.payment_method]}</span>
                <Link className="text-cyan hover:underline" to={`/customers/${o.customer_id}`}>Scheda cliente</Link>
              </div>
              <OrderTotals totals={o} currency={o.currency} />
              {o.notes && <p className="mt-3 text-sm text-muted">{o.notes}</p>}
            </Card>
            {can('payments.read') && <OrderPayments order={o} paid={o.paid} />}
            {can('orders.write') && actions[o.status] && (
              <Card title="Avanzamento">
                <div className="flex flex-wrap items-end gap-3">
                  <TextInput label="Nota (facoltativa)" maxLength={500} value={note} onChange={setNote} />
                  {actions[o.status].map(([status, label]) => (
                    <Button
                      key={status}
                      variant={status === 'cancelled' ? 'danger' : 'primary'}
                      disabled={send.isPending}
                      onClick={() => send.mutate({ method: 'PUT', path: `/orders/${id}/status`, body: { status, note } }, { onSuccess: () => setNote('') })}
                    >
                      {label}
                    </Button>
                  ))}
                </div>
                {send.error && <Alert>{describe(send.error)}</Alert>}
              </Card>
            )}
            <Card title="Cronologia">
              <ol className="space-y-2 text-sm">
                {o.history.map((h) => (
                  <li key={h.changed_at}>
                    <span className="font-medium">{labels[h.status]}</span>{' '}
                    <span className="text-muted">
                      {new Date(h.changed_at).toLocaleString('it-IT')} · {h.changed_by_name ?? 'Sistema'}
                      {h.note && ` · ${h.note}`}
                    </span>
                  </li>
                ))}
              </ol>
            </Card>
          </div>
        </>
      )}
    </Loaded>
  );
}
