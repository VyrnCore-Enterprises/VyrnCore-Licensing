import { useState } from 'react';
import { Link } from 'react-router';
import { describe, useApp } from '../api/client';
import {
  type Coupon, CURRENCIES, DECIMAL_PATTERN, type Discount, type Plan, billingLabel, decimalInput, money, percent,
} from '../api/commerce';
import { useGet, useSend } from '../api/hooks';
import { Alert, Badge, Button, Card, Empty, PageHeader, Table } from '../ds';
import { Loaded, SelectInput, TextInput } from '../ds/forms';

const emptyDiscount = { name: '', kind: 'percent', value: '', currency: 'EUR' };
const emptyCoupon = { code: '', discount_id: '', max: '' };

export function Pricing() {
  const { can } = useApp();
  const plans = useGet<Plan[]>('/plans');
  const discounts = useGet<Discount[]>('/discounts');
  const coupons = useGet<Coupon[]>('/coupons');
  const send = useSend();
  const [discount, setDiscount] = useState(emptyDiscount);
  const [coupon, setCoupon] = useState(emptyCoupon);
  const writable = can('pricing.write');
  const toggle = (path: string, active: boolean) => send.mutate({ method: 'PUT', path, body: { active: !active } });
  const toggleButton = (path: string, active: boolean) =>
    writable && <Button variant="secondary" onClick={() => toggle(path, active)}>{active ? 'Disattiva' : 'Riattiva'}</Button>;
  const state = (active: boolean) => <Badge tone={active ? 'success' : 'neutral'}>{active ? 'Attivo' : 'Disattivato'}</Badge>;

  return (
    <>
      <PageHeader title="Prezzi e piani" description="I piani si creano dalla scheda del prodotto." />
      <div className="space-y-4">
        {send.error && <Alert>{describe(send.error)}</Alert>}
        <Card title="Listino (IVA esclusa)">
          <Loaded query={plans}>
            {(rows) => (
              <Table headers={['Prodotto', 'Piano', 'Fatturazione', 'Prezzi', 'Stato']}>
                {rows.map((p) => (
                  <tr key={p.id}>
                    <td><Link className="text-cyan hover:underline" to={`/catalog/${p.product_id}`}>{p.product_name}</Link></td>
                    <td>{p.name}</td>
                    <td>{billingLabel(p)}</td>
                    <td className="tabular-nums">{p.prices.map((x) => money(x.amount, x.currency)).join(' · ') || '—'}</td>
                    <td>{state(p.active)}</td>
                  </tr>
                ))}
              </Table>
            )}
          </Loaded>
        </Card>
        <Card title="Sconti">
          <Loaded query={discounts}>
            {(rows) =>
              rows.length === 0 ? <Empty>Nessuno sconto.</Empty> : (
              <Table headers={['Nome', 'Valore', 'Stato', '']}>
                {rows.map((d) => (
                  <tr key={d.id}>
                    <td>{d.name}</td>
                    <td>{d.kind === 'percent' ? percent(d.value) : money(d.value, d.currency ?? 'EUR')}</td>
                    <td>{state(d.active)}</td>
                    <td className="text-right">{toggleButton(`/discounts/${d.id}/active`, d.active)}</td>
                  </tr>
                ))}
              </Table>
              )
            }
          </Loaded>
          {writable && (
            <form
              className="mt-4 grid items-end gap-4 sm:grid-cols-4"
              onSubmit={(e) => {
                e.preventDefault();
                send.mutate(
                  {
                    method: 'POST',
                    path: '/discounts',
                    body: {
                      name: discount.name, kind: discount.kind, value: decimalInput(discount.value),
                      currency: discount.kind === 'fixed' ? discount.currency : null, starts_at: null, ends_at: null,
                    },
                  },
                  { onSuccess: () => setDiscount(emptyDiscount) },
                );
              }}
            >
              <TextInput label="Nome sconto" required maxLength={100} value={discount.name} onChange={(name) => setDiscount({ ...discount, name })} />
              <SelectInput label="Tipo" value={discount.kind} onChange={(kind) => setDiscount({ ...discount, kind })} options={[['percent', 'Percentuale'], ['fixed', 'Importo fisso']]} />
              <TextInput label="Valore" required inputMode="decimal" pattern={DECIMAL_PATTERN} value={discount.value} onChange={(value) => setDiscount({ ...discount, value })} />
              {discount.kind === 'fixed' && <SelectInput label="Valuta" value={discount.currency} onChange={(currency) => setDiscount({ ...discount, currency })} options={CURRENCIES.map((c) => [c, c])} />}
              <div><Button type="submit" variant="secondary" disabled={send.isPending}>Crea sconto</Button></div>
            </form>
          )}
        </Card>
        <Card title="Codici promozionali">
          <Loaded query={coupons}>
            {(rows) =>
              rows.length === 0 ? <Empty>Nessun codice promozionale.</Empty> : (
              <Table headers={['Codice', 'Sconto', 'Utilizzi', 'Stato', '']}>
                {rows.map((c) => (
                  <tr key={c.id}>
                    <td className="font-mono">{c.code}</td>
                    <td>{c.discount_name}</td>
                    <td className="tabular-nums">{c.redemptions} / {c.max_redemptions ?? '∞'}</td>
                    <td>{state(c.active)}</td>
                    <td className="text-right">{toggleButton(`/coupons/${c.id}/active`, c.active)}</td>
                  </tr>
                ))}
              </Table>
              )
            }
          </Loaded>
          {writable && (
            <form
              className="mt-4 grid items-end gap-4 sm:grid-cols-4"
              onSubmit={(e) => {
                e.preventDefault();
                send.mutate(
                  {
                    method: 'POST',
                    path: '/coupons',
                    body: { code: coupon.code, discount_id: coupon.discount_id, max_redemptions: coupon.max ? Number(coupon.max) : null },
                  },
                  { onSuccess: () => setCoupon(emptyCoupon) },
                );
              }}
            >
              <TextInput label="Codice" required minLength={3} maxLength={40} value={coupon.code} onChange={(code) => setCoupon({ ...coupon, code: code.toUpperCase() })} />
              <SelectInput label="Sconto applicato" required value={coupon.discount_id} onChange={(discount_id) => setCoupon({ ...coupon, discount_id })} options={[['', 'Scegli…'], ...(discounts.data ?? []).map((d): [string, string] => [d.id, d.name])]} />
              <TextInput label="Utilizzi massimi" type="number" min={1} placeholder="Illimitati" value={coupon.max} onChange={(max) => setCoupon({ ...coupon, max })} />
              <div><Button type="submit" variant="secondary" disabled={send.isPending}>Crea codice</Button></div>
            </form>
          )}
        </Card>
      </div>
    </>
  );
}
