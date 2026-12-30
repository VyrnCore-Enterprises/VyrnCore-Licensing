import { useState } from 'react';
import { Link, useSearchParams } from 'react-router';
import { describe, useApp } from '../api/client';
import { DECIMAL_PATTERN, type Order, decimalInput, labels, money } from '../api/commerce';
import { type Payment, dateTime, engineLabels } from '../api/engine';
import { useGet, usePages, useSend } from '../api/hooks';
import { Alert, Badge, Button, Card, PageHeader, Table, Empty } from '../ds';
import { useAttemptKey } from '../ds/actions';
import { Loaded, SelectInput, TextInput, Paged, SearchInput, Toolbar } from '../ds/forms';

export function Payments() {
  // In the address, so the dashboard can link to a filtered list and "back" keeps the filter.
  const [params, setParams] = useSearchParams();
  const status = params.get('status') ?? '';
  const setStatus = (value: string) => setParams(value ? { status: value } : {}, { replace: true });
  const [q, setQ] = useState('');
  const payments = usePages<Payment>(`/payments?status=${status}&q=${encodeURIComponent(q)}`);
  return (
    <>
      <PageHeader title="Pagamenti" description="Incassi manuali e dal provider del sito. Nessun dato di carta viene memorizzato." />
      <div className="">
        <Card>
          <Toolbar>
            <SearchInput label="Cerca per ordine, cliente o riferimento" value={q} onChange={setQ} />
            <SelectInput label="Filtra per stato" value={status} onChange={setStatus} options={[['', 'Tutti'], ...['pending', 'succeeded', 'failed'].map((s): [string, string] => [s, engineLabels[s]])]} />
          </Toolbar>
          <Paged query={payments}>{(rows) => <PaymentList rows={rows} />}</Paged>
        </Card>
      </div>
    </>
  );
}

export function PaymentList({ rows }: { rows: Payment[] }) {
  const { can } = useApp();
  const [selected, setSelected] = useState<string | null>(null);
  const open = rows.find((p) => p.id === selected);
  if (rows.length === 0) return <Empty>Nessun pagamento.</Empty>;
  return (
    <>
      <Table headers={['Data', 'Ordine', 'Cliente', 'Metodo', 'Stato', 'Importo', 'Rimborsato', '']} numeric={['Importo', 'Rimborsato']}>
        {rows.map((p) => (
          <tr key={p.id}>
            <td className="whitespace-nowrap">{dateTime(p.created_at)}</td>
            <td className="whitespace-nowrap"><Link className="text-cyan hover:underline" to={`/orders/${p.order_id}`}>{p.order_number}</Link></td>
            <td>{p.billing_name}</td>
            <td>{labels[p.method]}{p.provider_reference && ` · ${p.provider_reference}`}</td>
            <td><Badge tone={p.status === 'succeeded' ? 'success' : p.status === 'failed' ? 'danger' : 'neutral'}>{engineLabels[p.status]}</Badge></td>
            <td className="text-right tabular-nums">{money(p.amount, p.currency)}</td>
            <td className="text-right tabular-nums">{Number(p.refunded) ? money(p.refunded, p.currency) : '—'}</td>
            <td>
              {can('payments.write') && (p.status === 'pending' || (p.status === 'succeeded' && Number(p.refunded) < Number(p.amount))) && (
                <Button variant="secondary" onClick={() => setSelected(p.id)}>{p.status === 'pending' ? 'Riconcilia' : 'Rimborsa'}</Button>
              )}
            </td>
          </tr>
        ))}
      </Table>
      {open && open.status === 'pending' && <Reconcile key={open.id} payment={open} />}
      {open && open.status === 'succeeded' && <Refund key={open.id} payment={open} />}
    </>
  );
}

function Reconcile({ payment }: { payment: Payment }) {
  const [reference, setReference] = useState(payment.provider_reference);
  const send = useSend();
  const resolve = (status: string) =>
    send.mutate({ method: 'PUT', path: `/payments/${payment.id}/status`, body: { status, reference } });
  return (
    <div className="mt-4 flex flex-wrap items-end gap-3 border-t border-line pt-4">
      <TextInput label="Riferimento bancario" maxLength={200} value={reference} onChange={setReference} />
      <Button disabled={send.isPending} onClick={() => resolve('succeeded')}>Segna incassato</Button>
      <Button variant="danger" disabled={send.isPending} onClick={() => resolve('failed')}>Segna fallito</Button>
      {send.error && <Alert>{describe(send.error)}</Alert>}
    </div>
  );
}

function Refund({ payment }: { payment: Payment }) {
  const [amount, setAmount] = useState('');
  const [reason, setReason] = useState('');
  const send = useSend();
  const attempt = useAttemptKey();
  return (
    <form
      className="mt-4 flex flex-wrap items-end gap-3 border-t border-line pt-4"
      onSubmit={(e) => {
        e.preventDefault();
        const body = { amount: decimalInput(amount), reason };
        send.mutate(
          { method: 'POST', path: `/payments/${payment.id}/refunds`, body, key: attempt.keyFor(body) },
          { onSuccess: () => { attempt.done(); setAmount(''); setReason(''); } },
        );
      }}
    >
      <TextInput label="Importo da rimborsare" required inputMode="decimal" pattern={DECIMAL_PATTERN} value={amount} onChange={setAmount} />
      <TextInput label="Motivo del rimborso" required maxLength={500} value={reason} onChange={setReason} />
      <Button type="submit" variant="danger" disabled={send.isPending}>Registra rimborso</Button>
      <p className="basis-full text-xs text-muted">Il denaro va restituito con la banca o dal pannello del provider. Un rimborso totale revoca licenze, diritti e abbonamenti dell’ordine.</p>
      {send.error && <Alert>{describe(send.error)}</Alert>}
    </form>
  );
}

/** Payments of one order, with the form to record a new one. */
export function OrderPayments({ order, paid }: { order: Order; paid: string }) {
  const { can } = useApp();
  const payments = useGet<Payment[]>(`/payments?order_id=${order.id}`);
  const send = useSend();
  const attempt = useAttemptKey();
  const [amount, setAmount] = useState('');
  const [method, setMethod] = useState(order.payment_method);
  const [status, setStatus] = useState('succeeded');
  const [reference, setReference] = useState('');
  const paidInFull = Number(paid) >= Number(order.total);
  // In cents, so that no rounding slips into the field; the server checks it anyway.
  const due = ((Math.round(Number(order.total) * 100) - Math.round(Number(paid) * 100)) / 100).toFixed(2);

  return (
    <Card title="Pagamenti">
      <p className="mb-3 text-sm">
        Incassato <span className="font-semibold tabular-nums">{money(paid, order.currency)}</span> di {money(order.total, order.currency)}.
        {!paidInFull && <span className="text-muted"> Licenze e abbonamenti si attivano a pagamento completo.</span>}
      </p>
      <Loaded query={payments}>{(rows) => <PaymentList rows={rows} />}</Loaded>
      {can('payments.write') && !paidInFull && order.status !== 'cancelled' && (
        <form
          className="mt-4 grid items-end gap-3 border-t border-line pt-4 sm:grid-cols-4"
          onSubmit={(e) => {
            e.preventDefault();
            const body = { order_id: order.id, amount: decimalInput(amount), method, status, reference };
            send.mutate(
              { method: 'POST', path: '/payments', body, key: attempt.keyFor(body) },
              { onSuccess: () => { attempt.done(); setAmount(''); setReference(''); } },
            );
          }}
        >
          <TextInput label="Importo" required inputMode="decimal" pattern={DECIMAL_PATTERN} value={amount} onChange={setAmount} />
          <SelectInput label="Metodo" value={method} onChange={setMethod} options={['bank_transfer', 'card', 'cash', 'other'].map((m) => [m, labels[m]])} />
          <SelectInput label="Esito" value={status} onChange={setStatus} options={[['succeeded', 'Incassato'], ['pending', 'In attesa']]} />
          <TextInput label="Riferimento" maxLength={200} value={reference} onChange={setReference} />
          <div className="flex flex-wrap gap-3 sm:col-span-4">
            <Button type="submit" disabled={send.isPending}>Registra pagamento</Button>
            <Button variant="secondary" onClick={() => setAmount(due.replace('.', ','))}>Usa il residuo ({money(due, order.currency)})</Button>
          </div>
          {send.error && <Alert>{describe(send.error)}</Alert>}
        </form>
      )}
    </Card>
  );
}
