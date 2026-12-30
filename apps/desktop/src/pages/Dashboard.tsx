import { ChevronRight } from 'lucide-react';
import { Link } from 'react-router';
import { type Dashboard as Data, money } from '../api/commerce';
import { useApp } from '../api/client';
import { useGet } from '../api/hooks';
import { OrderBadge, Card, PageHeader, Table, Empty } from '../ds';
import { Loaded } from '../ds/forms';
import { MonthlyChart } from './MonthlyChart';
import type { Metrics } from './Reports';

export function Dashboard() {
  const { me, can } = useApp();
  const query = useGet<Data>('/dashboard');
  const metrics = useGet<Metrics>('/reports/metrics', can('reports.read'));
  return (
    <>
      <PageHeader title="Dashboard" description={`Ciao ${me.display_name.split(' ')[0]}. Ecco come sta andando.`} />
      <Loaded query={query}>
        {(data) => {
          const sales = data.sales.length ? data.sales : [{ currency: 'EUR', all_time: '0', this_month: '0' }];
          const attention = [
            { count: data.pending_orders, text: 'Ordini in attesa', to: '/orders?status=pending', permission: 'orders.read' },
            { count: data.past_due_subscriptions, text: 'Abbonamenti da pagare', to: '/subscriptions', permission: 'subscriptions.read' },
            { count: data.expiring_subscriptions, text: 'Abbonamenti in scadenza entro 30 giorni', to: '/subscriptions', permission: 'subscriptions.read' },
            { count: data.payments_failed_this_month, text: 'Pagamenti falliti nel mese', to: '/payments?status=failed', permission: 'payments.read' },
          ].filter((a) => a.count > 0 && can(a.permission));
          return (
            <div className="space-y-5">
              <div className="grid gap-5 xl:grid-cols-[2fr_1fr]">
                <div className="space-y-5">
                  {sales.map((s) => {
                    const collected = data.collected.find((c) => c.currency === s.currency);
                    const recurring = metrics.data?.currencies.find((c) => c.currency === s.currency);
                    return (
                      <Card key={s.currency}>
                        <p className="text-sm text-muted">Vendite di questo mese ({s.currency})</p>
                        <p className="mt-1 font-display text-5xl font-semibold tracking-tight tabular-nums">{money(s.this_month, s.currency)}</p>
                        <dl className="mt-4 grid grid-cols-2 gap-x-6 gap-y-3 border-t border-line pt-4 sm:grid-cols-3">
                          <Figure label="Incassato nel mese" value={money(collected?.this_month ?? '0', s.currency)} />
                          <Figure label="Vendite totali" value={money(s.all_time, s.currency)} />
                          <Figure label="Incassato totale" value={money(collected?.all_time ?? '0', s.currency)} />
                          {recurring && <Figure label="Ricavo ricorrente mensile (MRR)" value={money(recurring.mrr, s.currency)} />}
                          {recurring && <Figure label="Ricavo ricorrente annuo (ARR)" value={money(recurring.arr, s.currency)} />}
                        </dl>
                        {data.sales.length > 0 && (
                          <div className="mt-6">
                            <MonthlyChart label="Vendite" currency={s.currency} trend={data.trend.filter((t) => t.currency === s.currency)} />
                          </div>
                        )}
                      </Card>
                    );
                  })}
                </div>
                <div className="space-y-5">
                  <Card title="Da controllare">
                    {attention.length === 0 ? (
                      <p className="text-sm text-muted">Niente in sospeso.</p>
                    ) : (
                      <ul className="-my-2 divide-y divide-line">
                        {attention.map((a) => (
                          <li key={a.text}>
                            <Link to={a.to} className="flex items-center gap-3 py-2.5 text-sm hover:text-cyan">
                              <span className="w-8 font-display text-xl font-semibold text-warn tabular-nums">{a.count}</span>
                              <span className="flex-1">{a.text}</span>
                              <ChevronRight size={16} aria-hidden className="text-muted" />
                            </Link>
                          </li>
                        ))}
                      </ul>
                    )}
                  </Card>
                  <Card title="Il mese in breve">
                    <dl className="grid grid-cols-2 gap-4">
                      <Figure label="Abbonamenti attivi" value={String(data.active_subscriptions)} />
                      <Figure label="In prova" value={String(data.trialing_subscriptions)} />
                      <Figure label="Pagamenti riusciti" value={String(data.payments_succeeded_this_month)} />
                      <Figure label="Nuovi clienti" value={String(data.new_customers_this_month)} />
                    </dl>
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
                    {data.top_products.length === 0 && <Empty>Nessuna vendita confermata.</Empty>}
                  </Card>
                </div>
              </div>
              <Card title="Ordini recenti">
                <Table headers={['Numero', 'Cliente', 'Stato', 'Totale']} numeric={['Totale']}>
                  {data.recent_orders.map((o) => (
                    <tr key={o.id}>
                      <td><Link className="text-cyan hover:underline" to={`/orders/${o.id}`}>{o.number}</Link></td>
                      <td>{o.billing_name}</td>
                      <td><OrderBadge status={o.status} /></td>
                      <td className="text-right tabular-nums">{money(o.total, o.currency)}</td>
                    </tr>
                  ))}
                </Table>
                {data.recent_orders.length === 0 && <Empty>Nessun ordine.</Empty>}
              </Card>
              <p className="text-xs text-muted">Vendite: ordini confermati o evasi. Incassato: pagamenti riusciti meno rimborsi. MRR e ARR: abbonamenti paganti, IVA esclusa.</p>
            </div>
          );
        }}
      </Loaded>
    </>
  );
}

function Figure({ label, value }: { label: string; value: string }) {
  return (
    <div>
      <dt className="text-xs text-muted">{label}</dt>
      <dd className="mt-0.5 text-lg font-semibold tabular-nums">{value}</dd>
    </div>
  );
}
