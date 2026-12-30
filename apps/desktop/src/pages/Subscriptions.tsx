import { useState } from 'react';
import { Link, useParams } from 'react-router';
import { describe, useApp } from '../api/client';
import { type CustomerSummary, CURRENCIES, type Plan, billingLabel, labels, money } from '../api/commerce';
import { type Subscription, type SubscriptionDetail as Detail, date, dateTime, engineLabels } from '../api/engine';
import { useGet, usePages, useSend } from '../api/hooks';
import { Alert, Badge, Button, Card, PageHeader, Table, Empty, CreatePanel } from '../ds';
import { ConfirmButton } from '../ds/actions';
import { Loaded, SelectInput, TextInput, Paged, SearchInput } from '../ds/forms';

const tone = (status: string) =>
  status === 'active' || status === 'trialing' ? 'success' : status === 'past_due' ? 'danger' : 'neutral';

export function SubscriptionTable({ rows }: { rows: Subscription[] }) {
  if (rows.length === 0) return <Empty>Nessun abbonamento.</Empty>;
  return (
    <Table headers={['Cliente', 'Prodotto e piano', 'Stato', 'Fine periodo', 'Rinnovo', 'Prezzo']}>
      {rows.map((s) => (
        <tr key={s.id}>
          <td>{s.customer_name}</td>
          <td><Link className="text-cyan hover:underline" to={`/subscriptions/${s.id}`}>{s.product_name} — {s.plan_name}</Link></td>
          <td><Badge tone={tone(s.status)}>{engineLabels[s.status]}</Badge></td>
          <td>{date(s.current_period_end)}</td>
          <td>{s.auto_renew ? 'Automatico' : 'No'}</td>
          <td className="text-right tabular-nums">{s.quantity} × {money(s.unit_price, s.currency)}</td>
        </tr>
      ))}
    </Table>
  );
}

export function Subscriptions() {
  const { can } = useApp();
  const [q, setQ] = useState('');
  const subscriptions = usePages<Subscription>(`/subscriptions?q=${encodeURIComponent(q)}`);
  const run = useSend<{ renewal_orders: number; past_due: number; expired: number }>();
  return (
    <>
      <PageHeader title="Abbonamenti" description="Un abbonamento nasce da un ordine pagato di un piano ricorrente, o da una prova gratuita." />
      <div className="space-y-4">
        <Card>
          <div className="mb-4">
            <SearchInput label="Cerca per cliente o prodotto" value={q} onChange={setQ} />
          </div>
          <Paged query={subscriptions}>{(rows) => <SubscriptionTable rows={rows} />}</Paged>
        </Card>
        {can('subscriptions.write') && (
          <>
            <Card title="Rinnovi e scadenze">
              <p className="mb-3 text-sm text-muted">Il server li elabora ogni ora. Gli ordini di rinnovo sono emessi 14 giorni prima della scadenza.</p>
              <Button variant="secondary" disabled={run.isPending} onClick={() => run.mutate({ method: 'POST', path: '/subscriptions/run-billing', body: {} })}>Elabora adesso</Button>
              {run.data && <Alert tone="success">Ordini di rinnovo: {run.data.renewal_orders}. Da pagare: {run.data.past_due}. Scaduti: {run.data.expired}.</Alert>}
              {run.error && <Alert>{describe(run.error)}</Alert>}
            </Card>
            {can('customers.read') && can('pricing.read') && <Trial />}
          </>
        )}
      </div>
    </>
  );
}

function Trial() {
  const customers = useGet<CustomerSummary[]>('/customers');
  const plans = useGet<Plan[]>('/plans');
  const send = useSend();
  const [customer, setCustomer] = useState('');
  const [plan, setPlan] = useState('');
  const [currency, setCurrency] = useState('EUR');
  const [quantity, setQuantity] = useState('1');
  const [renew, setRenew] = useState(true);
  const trials = (plans.data ?? []).filter((p) => p.active && p.trial_days > 0 && p.prices.some((x) => x.currency === currency));

  return (
    <CreatePanel title="Avvia una prova gratuita">
      <form
        className="grid items-end gap-4 sm:grid-cols-4"
        onSubmit={(e) => {
          e.preventDefault();
          send.mutate({ method: 'POST', path: '/subscriptions', body: { customer_id: customer, plan_id: plan, currency, quantity: Number(quantity), auto_renew: renew } });
        }}
      >
        <SelectInput label="Cliente" required value={customer} onChange={setCustomer} options={[['', 'Scegli…'], ...(customers.data ?? []).filter((c) => c.status === 'active').map((c): [string, string] => [c.id, c.name])]} />
        <SelectInput label="Piano con prova" required value={plan} onChange={setPlan} options={[['', 'Scegli…'], ...trials.map((p): [string, string] => [p.id, `${p.product_name} — ${p.name} (${p.trial_days} giorni)`])]} />
        <SelectInput label="Valuta" value={currency} onChange={setCurrency} options={CURRENCIES.map((c) => [c, c])} />
        <TextInput label="Quantità" type="number" min={1} max={100000} required value={quantity} onChange={setQuantity} />
        <label className="flex items-center gap-2 text-sm"><input type="checkbox" checked={renew} onChange={(e) => setRenew(e.target.checked)} /> Rinnovo automatico a fine prova</label>
        <div><Button type="submit" variant="secondary" disabled={send.isPending}>Avvia prova</Button></div>
        {send.error && <Alert>{describe(send.error)}</Alert>}
      </form>
    </CreatePanel>
  );
}

export function SubscriptionDetail() {
  const { id = '' } = useParams();
  const query = useGet<Detail>(`/subscriptions/${id}`);
  return <Loaded query={query}>{(s) => <Manage subscription={s} />}</Loaded>;
}

function Manage({ subscription: s }: { subscription: Detail }) {
  const { can } = useApp();
  const plans = useGet<Plan[]>(`/plans?product_id=${s.product_id}`, can('pricing.read'));
  const send = useSend();
  const [plan, setPlan] = useState('');
  const path = `/subscriptions/${s.id}`;
  const post = (action: string, body: unknown = {}) => send.mutate({ method: 'POST', path: `${path}/${action}`, body });
  const live = s.status !== 'cancelled' && s.status !== 'expired';
  const choices = (plans.data ?? []).filter((p) => p.active && p.billing !== 'one_time' && p.prices.some((x) => x.currency === s.currency));

  return (
    <>
      <PageHeader back={{ to: '/subscriptions', label: 'Abbonamenti' }} title={`${s.product_name} — ${s.plan_name}`} description={s.customer_name} />
      <div className="space-y-4">
        <Card>
          <div className="flex flex-wrap items-center gap-3 text-sm">
            <Badge tone={tone(s.status)}>{engineLabels[s.status]}</Badge>
            <span>{s.quantity} × {money(s.unit_price, s.currency)} (IVA esclusa)</span>
            <span className="text-muted">Periodo {date(s.current_period_start)} – {date(s.current_period_end)}</span>
            <span className="text-muted">{live && s.auto_renew ? `Prossima fatturazione ${date(s.current_period_end)}` : 'Nessun rinnovo'}</span>
            {s.pending_plan_name && <Badge tone="accent">Al rinnovo: {s.pending_plan_name}</Badge>}
          </div>
          {can('subscriptions.write') && live && (
            <div className="mt-4 flex flex-wrap items-end gap-3 border-t border-line pt-4">
              {s.status === 'suspended'
                ? <Button onClick={() => post('resume')}>Riattiva</Button>
                : <Button variant="secondary" onClick={() => post('suspend')}>Sospendi</Button>}
              <Button variant="secondary" onClick={() => send.mutate({ method: 'PUT', path: `${path}/auto-renew`, body: { enabled: !s.auto_renew } })}>
                {s.auto_renew ? 'Disattiva rinnovo automatico' : 'Attiva rinnovo automatico'}
              </Button>
              <ConfirmButton confirm="Conferma: cessa subito" onConfirm={() => post('cancel', { at_period_end: false })}>Cancella subito</ConfirmButton>
              {choices.length > 1 && (
                <>
                  <SelectInput label="Cambia piano dal prossimo rinnovo" value={plan} onChange={setPlan} options={[['', 'Scegli…'], ...choices.map((p): [string, string] => [p.id, `${p.name} (${billingLabel(p)})`])]} />
                  <Button variant="secondary" disabled={!plan} onClick={() => send.mutate({ method: 'PUT', path: `${path}/plan`, body: { plan_id: plan } })}>Cambia piano</Button>
                </>
              )}
            </div>
          )}
          {send.error && <Alert>{describe(send.error)}</Alert>}
        </Card>
        <Card title="Ordini e pagamenti">
          <Table headers={['Ordine', 'Data', 'Stato', 'Incassato', 'Totale']}>
            {s.orders.map((o) => (
              <tr key={o.id}>
                <td><Link className="text-cyan hover:underline" to={`/orders/${o.id}`}>{o.number}</Link></td>
                <td>{date(o.created_at)}</td>
                <td>{labels[o.status]}</td>
                <td className="tabular-nums">{money(o.paid, s.currency)}</td>
                <td className="tabular-nums">{money(o.total, s.currency)}</td>
              </tr>
            ))}
          </Table>
        </Card>
        <Card title="Storico">
          <ol className="space-y-1 text-sm">
            {s.events.map((e, i) => (
              <li key={i}>{engineLabels[e.event] ?? e.event} <span className="text-muted">{dateTime(e.occurred_at)} · {e.actor_name ?? 'Sistema'}</span></li>
            ))}
          </ol>
        </Card>
      </div>
    </>
  );
}
