import { Link } from 'react-router';
import { type Dashboard as Data, labels, money } from '../api/commerce';
import { useApp } from '../api/client';
import { useGet } from '../api/hooks';
import { Badge, Card, PageHeader, Table } from '../ds';
import { Loaded } from '../ds/forms';
import { MonthlyChart } from './MonthlyChart';
import type { Metrics } from './Reports';

export function Dashboard() {
  const { can } = useApp();
  const query = useGet<Data>('/dashboard');
  const metrics = useGet<Metrics>('/reports/metrics', can('reports.read'));
  return (
    <>
      <PageHeader
        title="Dashboard"
        description="Vendite: ordini confermati o evasi. Incassato: pagamenti riusciti meno rimborsi. MRR e ARR: abbonamenti paganti, IVA esclusa."
      />
      <Loaded query={query}>
        {(data) => (
          <div className="max-w-6xl space-y-4">
            <div className="grid gap-4 sm:grid-cols-2 xl:grid-cols-4">
              {(data.sales.length ? data.sales : [{ currency: 'EUR', all_time: '0', this_month: '0' }]).map((s) => (
                <div key={s.currency} className="contents">
                  <Tile label={`Vendite del mese (${s.currency})`} value={money(s.this_month, s.currency)} />
                  <Tile label={`Vendite totali (${s.currency})`} value={money(s.all_time, s.currency)} />
                </div>
              ))}
              {data.collected.map((c) => (
                <div key={c.currency} className="contents">
                  <Tile label={`Incassato nel mese (${c.currency})`} value={money(c.this_month, c.currency)} />
                  <Tile label={`Incassato totale (${c.currency})`} value={money(c.all_time, c.currency)} />
                </div>
              ))}
              {metrics.data?.currencies.map((c) => (
                <div key={c.currency} className="contents">
                  <Tile label={`MRR (${c.currency})`} value={money(c.mrr, c.currency)} />
                  <Tile label={`ARR (${c.currency})`} value={money(c.arr, c.currency)} />
                </div>
              ))}
              <Tile label="Abbonamenti attivi" value={String(data.active_subscriptions)} />
              <Tile label="In prova" value={String(data.trialing_subscriptions)} />
              <Tile label="In scadenza (30 giorni)" value={String(data.expiring_subscriptions)} />
              <Tile label="Abbonamenti da pagare" value={String(data.past_due_subscriptions)} />
              <Tile label="Pagamenti riusciti nel mese" value={String(data.payments_succeeded_this_month)} />
              <Tile label="Pagamenti falliti nel mese" value={String(data.payments_failed_this_month)} />
              <Tile label="Ordini in attesa" value={String(data.pending_orders)} />
              <Tile label="Nuovi clienti del mese" value={String(data.new_customers_this_month)} />
            </div>
            {data.sales.map((s) => (
              <Card key={s.currency} title={`Andamento vendite, ultimi 12 mesi (${s.currency})`}>
                <MonthlyChart label="Vendite" currency={s.currency} trend={data.trend.filter((t) => t.currency === s.currency)} />
              </Card>
            ))}
            <div className="grid gap-4 xl:grid-cols-[2fr_1fr]">
              <Card title="Ordini recenti">
                <Table headers={['Numero', 'Cliente', 'Stato', 'Totale']}>
                  {data.recent_orders.map((o) => (
                    <tr key={o.id}>
                      <td><Link className="text-cyan hover:underline" to={`/orders/${o.id}`}>{o.number}</Link></td>
                      <td>{o.billing_name}</td>
                      <td><Badge>{labels[o.status]}</Badge></td>
                      <td className="text-right tabular-nums">{money(o.total, o.currency)}</td>
                    </tr>
                  ))}
                </Table>
                {data.recent_orders.length === 0 && <p className="mt-3 text-sm text-muted">Nessun ordine.</p>}
              </Card>
              <Card title="Prodotti più venduti">
                <ol className="space-y-2 text-sm">
                  {data.top_products.map((p) => (
                    <li key={p.name} className="flex justify-between gap-3">
                      <span>{p.name}</span>
                      <span className="tabular-nums text-muted">{p.quantity}</span>
                    </li>
                  ))}
                </ol>
                {data.top_products.length === 0 && <p className="text-sm text-muted">Nessuna vendita confermata.</p>}
              </Card>
            </div>
          </div>
        )}
      </Loaded>
    </>
  );
}

function Tile({ label, value }: { label: string; value: string }) {
  return (
    <div className="rounded-xl border border-line bg-surface p-4">
      <p className="text-xs text-muted">{label}</p>
      <p className="mt-1 text-2xl font-semibold">{value}</p>
    </div>
  );
}
