import { type FormEvent, useRef, useState } from 'react';
import { useNavigate } from 'react-router';
import { describe, useApp } from '../api/client';
import {
  type CustomerSummary, CURRENCIES, DECIMAL_PATTERN, type Plan, type Totals, billingLabel,
  decimalInput, labels, money,
} from '../api/commerce';
import { useGet, useSend } from '../api/hooks';
import { Alert, Button, Card, PageHeader } from '../ds';
import { RecordSelect, SelectInput, TextInput } from '../ds/forms';
import { OrderTotals } from './Orders';

const emptyLine = { plan_id: '', quantity: '1', unit_price: '' };

export function OrderNew() {
  const { can } = useApp();
  const plans = useGet<Plan[]>('/plans');
  const [customer, setCustomer] = useState('');
  const [currency, setCurrency] = useState('EUR');
  const [payment, setPayment] = useState('bank_transfer');
  const [coupon, setCoupon] = useState('');
  const [notes, setNotes] = useState('');
  const [lines, setLines] = useState([emptyLine]);
  const quote = useSend<Totals>();
  const create = useSend<{ id: string }>();
  const navigate = useNavigate();
  /** One key per distinct order: a retry or double click cannot create a second one. */
  const attempt = useRef({ body: '', key: '' });

  const body = () => ({
    customer_id: customer,
    currency,
    payment_method: payment,
    coupon_code: coupon.trim() || null,
    discount_id: null,
    notes,
    items: lines.map((l) => ({
      plan_id: l.plan_id,
      quantity: Number(l.quantity),
      unit_price: l.unit_price ? decimalInput(l.unit_price) : null,
    })),
  });
  // A shown quote is valid only for the exact order it was computed for.
  const current = JSON.stringify(body());
  const quoted = quote.data && quote.variables && JSON.stringify(quote.variables.body) === current;

  const sellable = (plans.data ?? []).filter(
    (p) => p.active && (!p.customer_id || p.customer_id === customer) && p.prices.some((x) => x.currency === currency),
  );
  const planOptions: [string, string][] = [
    ['', 'Scegli…'],
    ...sellable.map((p): [string, string] => [
      p.id,
      `${p.product_name} — ${p.name} (${billingLabel(p)}, ${money(p.prices.find((x) => x.currency === currency)!.amount, currency)})`,
    ]),
  ];
  const setLine = (index: number, key: keyof typeof emptyLine) => (value: string) =>
    setLines(lines.map((l, i) => (i === index ? { ...l, [key]: value } : l)));

  function calculate(event: FormEvent) {
    event.preventDefault();
    create.reset();
    quote.mutate({ method: 'POST', path: '/orders/quote', body: body() });
  }

  function confirm() {
    if (attempt.current.body !== current) attempt.current = { body: current, key: crypto.randomUUID() };
    create.mutate(
      { method: 'POST', path: '/orders', body: body(), key: attempt.current.key },
      { onSuccess: ({ id }) => navigate(`/orders/${id}`) },
    );
  }

  const failure = plans.error ?? quote.error ?? create.error;
  return (
    <>
      <PageHeader back={{ to: '/orders', label: 'Ordini' }} title="Nuovo ordine" description="Prezzi IVA esclusa. I totali sono calcolati dal server." />
      <div className="space-y-4">
        <Card>
          <form onSubmit={calculate} className="grid gap-4 sm:grid-cols-2">
            <RecordSelect label="Cliente" path="/customers" required value={customer} onChange={setCustomer} empty="Scegli…" accept={(c: CustomerSummary) => c.status === 'active'} />
            <SelectInput label="Valuta" value={currency} onChange={setCurrency} options={CURRENCIES.map((c) => [c, c])} />
            <SelectInput label="Metodo di pagamento" value={payment} onChange={setPayment} options={['bank_transfer', 'card', 'cash', 'other'].map((p) => [p, labels[p]])} />
            <TextInput label="Codice promozionale" maxLength={40} value={coupon} onChange={(v) => setCoupon(v.toUpperCase())} />
            {lines.map((line, i) => (
              <div key={i} className="grid items-end gap-3 sm:col-span-2 sm:grid-cols-[3fr_1fr_1fr_auto]">
                <SelectInput label={`Piano, riga ${i + 1}`} required value={line.plan_id} onChange={setLine(i, 'plan_id')} options={planOptions} />
                <TextInput label="Quantità" type="number" min={1} max={100000} required value={line.quantity} onChange={setLine(i, 'quantity')} />
                {can('pricing.write') ? (
                  <TextInput label="Prezzo concordato" pattern={DECIMAL_PATTERN} placeholder="Listino" value={line.unit_price} onChange={setLine(i, 'unit_price')} />
                ) : <span />}
                {lines.length > 1 && (
                  <Button variant="danger" onClick={() => setLines(lines.filter((_, x) => x !== i))}>Rimuovi</Button>
                )}
              </div>
            ))}
            {plans.data && sellable.length === 0 && (
              <p className="text-sm text-warn sm:col-span-2">Nessun piano in vendita in {currency}: aggiungi un prezzo dalla scheda del prodotto.</p>
            )}
            <div className="sm:col-span-2">
              <Button variant="secondary" onClick={() => setLines([...lines, emptyLine])}>Aggiungi riga</Button>
            </div>
            <div className="sm:col-span-2">
              <TextInput label="Note sull’ordine" maxLength={2000} value={notes} onChange={setNotes} />
            </div>
            {/* The next step until there is a summary to confirm. */}
            <div><Button type="submit" variant={quoted ? 'secondary' : 'primary'} disabled={quote.isPending}>Calcola totali</Button></div>
          </form>
        </Card>
        {failure && <Alert>{describe(failure)}</Alert>}
        {quoted && quote.data && (
          <Card title="Riepilogo">
            <OrderTotals totals={quote.data} currency={currency} />
            <Button className="mt-4" disabled={create.isPending} onClick={confirm}>Crea ordine</Button>
          </Card>
        )}
      </div>
    </>
  );
}
