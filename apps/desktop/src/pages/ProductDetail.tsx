import { useState } from 'react';
import { useParams } from 'react-router';
import { describe, useApp } from '../api/client';
import {
  type Category, type CustomerSummary, CURRENCIES, DECIMAL_PATTERN, type Plan,
  type PriceRecord, type Product, type ProductDetail as Detail, billingLabel, decimalInput, money,
} from '../api/commerce';
import { useGet, useSend } from '../api/hooks';
import { Alert, Badge, Button, Card, PageHeader, Table, inputClass, Empty } from '../ds';
import { Loaded, SelectInput, TextInput } from '../ds/forms';
import { Attachments } from './Attachments';
import { Features } from './Features';
import { ProductForm } from './ProductForm';

export function ProductDetail() {
  const { id = '' } = useParams();
  const { can } = useApp();
  const product = useGet<Detail>(`/products/${id}`);
  const categories = useGet<Category[]>('/categories');
  const send = useSend();
  const writable = can('catalog.write');

  return (
    <Loaded query={product}>
      {(data) => {
        const { assets, bundle_items, id: _, ...fields } = data;
        return (
          <>
            <PageHeader back={{ to: '/catalog', label: 'Catalogo' }} title={data.name} description={data.sku} />
            <div className="space-y-4">
              <Card title="Scheda prodotto">
                <ProductForm
                  key={data.version}
                  initial={fields}
                  categories={categories.data ?? []}
                  submitLabel="Salva prodotto"
                  readOnly={!writable}
                  pending={send.isPending}
                  error={send.error}
                  onSubmit={(body) => send.mutate({ method: 'PUT', path: `/products/${id}`, body })}
                />
              </Card>
              {data.product_type === 'bundle' && <Bundle productId={id} items={bundle_items} writable={writable} />}
              {can('pricing.read') && <Plans productId={id} />}
              {data.product_type !== 'bundle' && <Features productId={id} />}
              <Attachments
                title="Immagini e allegati"
                files={assets}
                writable={writable}
                uploadPath={`/products/${id}/assets`}
                downloadPath={(file) => `/assets/${file}`}
                archivePath={(file) => `/assets/${file}/archive`}
              />
            </div>
          </>
        );
      }}
    </Loaded>
  );
}

function Bundle({ productId, items, writable }: { productId: string; items: Detail['bundle_items']; writable: boolean }) {
  const products = useGet<Product[]>('/products');
  const send = useSend();
  const [choice, setChoice] = useState('');
  const [quantity, setQuantity] = useState('1');
  const name = (id: string) => products.data?.find((p) => p.id === id)?.name ?? id;
  const save = (next: Detail['bundle_items']) =>
    send.mutate({ method: 'PUT', path: `/products/${productId}/bundle-items`, body: next });

  return (
    <Card title="Contenuto del bundle">
      <ul className="mb-4 space-y-2 text-sm">
        {items.map((item) => (
          <li key={item.product_id} className="flex items-center gap-3">
            <span>{item.quantity} × {name(item.product_id)}</span>
            {writable && <Button variant="danger" onClick={() => save(items.filter((i) => i !== item))}>Rimuovi</Button>}
          </li>
        ))}
        {items.length === 0 && <li className="text-muted">Il bundle è vuoto.</li>}
      </ul>
      {writable && (
        <form
          className="flex flex-wrap items-end gap-3"
          onSubmit={(e) => {
            e.preventDefault();
            save([...items.filter((i) => i.product_id !== choice), { product_id: choice, quantity: Number(quantity) }]);
          }}
        >
          <SelectInput label="Prodotto incluso" required value={choice} onChange={setChoice} options={[['', 'Scegli…'], ...(products.data ?? []).filter((p) => p.product_type !== 'bundle').map((p): [string, string] => [p.id, p.name])]} />
          <TextInput label="Quantità inclusa" type="number" min={1} max={10000} required value={quantity} onChange={setQuantity} />
          <Button type="submit" variant="secondary" disabled={send.isPending}>Aggiungi al bundle</Button>
        </form>
      )}
      {send.error && <Alert>{describe(send.error)}</Alert>}
    </Card>
  );
}

const emptyPlan = { name: '', billing: 'one_time', interval_count: '1', trial_days: '0', customer_id: '' };

function Plans({ productId }: { productId: string }) {
  const { can } = useApp();
  const plans = useGet<Plan[]>(`/plans?product_id=${productId}`);
  const customers = useGet<CustomerSummary[]>('/customers', can('customers.read'));
  const send = useSend();
  const [form, setForm] = useState(emptyPlan);
  const writable = can('pricing.write');
  const set = (key: keyof typeof emptyPlan) => (value: string) => setForm({ ...form, [key]: value });
  const recurring = form.billing !== 'one_time';

  return (
    <Card title="Piani e prezzi (IVA esclusa)">
      <Loaded query={plans}>
        {(rows) => (
          <div className="space-y-3">
            {rows.map((plan) => <PlanRow key={plan.id} plan={plan} writable={writable} />)}
            {rows.length === 0 && <Empty>Nessun piano: il prodotto non è ordinabile.</Empty>}
          </div>
        )}
      </Loaded>
      {writable && (
        <form
          className="mt-5 grid gap-4 border-t border-line pt-5 sm:grid-cols-3"
          onSubmit={(e) => {
            e.preventDefault();
            send.mutate(
              {
                method: 'POST',
                path: '/plans',
                body: {
                  product_id: productId,
                  name: form.name,
                  billing: form.billing,
                  interval_count: recurring ? Number(form.interval_count) : 1,
                  trial_days: recurring ? Number(form.trial_days) : 0,
                  customer_id: form.customer_id || null,
                },
              },
              { onSuccess: () => setForm(emptyPlan) },
            );
          }}
        >
          <TextInput label="Nome piano" required maxLength={100} value={form.name} onChange={set('name')} />
          <SelectInput label="Fatturazione" value={form.billing} onChange={set('billing')} options={[['one_time', 'Una tantum'], ['month', 'A mesi'], ['year', 'Ad anni']]} />
          <SelectInput label="Riservato al cliente" value={form.customer_id} onChange={set('customer_id')} options={[['', 'Tutti'], ...(customers.data ?? []).map((c): [string, string] => [c.id, c.name])]} />
          {recurring && <TextInput label="Ogni quanti periodi" type="number" min={1} max={120} required value={form.interval_count} onChange={set('interval_count')} />}
          {recurring && <TextInput label="Giorni di prova" type="number" min={0} max={365} required value={form.trial_days} onChange={set('trial_days')} />}
          <div className="self-end"><Button type="submit" variant="secondary" disabled={send.isPending}>Crea piano</Button></div>
          {send.error && <Alert>{describe(send.error)}</Alert>}
        </form>
      )}
    </Card>
  );
}

function PlanRow({ plan, writable }: { plan: Plan; writable: boolean }) {
  const [currency, setCurrency] = useState('EUR');
  const [amount, setAmount] = useState('');
  const [showHistory, setShowHistory] = useState(false);
  const history = useGet<PriceRecord[]>(`/plans/${plan.id}/prices`, showHistory);
  const send = useSend();

  return (
    <div className="rounded-lg border border-line p-3">
      <div className="flex flex-wrap items-center gap-2 text-sm">
        <span className="font-medium">{plan.name}</span>
        <Badge tone="accent">{billingLabel(plan)}</Badge>
        {plan.trial_days > 0 && <Badge>Prova {plan.trial_days} giorni</Badge>}
        {plan.customer_id && <Badge>Personalizzato</Badge>}
        {!plan.active && <Badge tone="danger">Disattivato</Badge>}
        <span className="ml-auto tabular-nums">
          {plan.prices.map((p) => money(p.amount, p.currency)).join(' · ') || 'Nessun prezzo'}
        </span>
      </div>
      <div className="mt-3 flex flex-wrap items-center gap-2">
        {writable && (
          <form
            className="flex flex-wrap items-center gap-2"
            onSubmit={(e) => {
              e.preventDefault();
              send.mutate(
                { method: 'POST', path: `/plans/${plan.id}/prices`, body: { currency, amount: decimalInput(amount) } },
                { onSuccess: () => setAmount('') },
              );
            }}
          >
            <input aria-label={`Nuovo prezzo per ${plan.name}`} className={`${inputClass} !w-32`} required inputMode="decimal" pattern={DECIMAL_PATTERN} value={amount} onChange={(e) => setAmount(e.target.value)} />
            <select aria-label={`Valuta per ${plan.name}`} className={`${inputClass} !w-24`} value={currency} onChange={(e) => setCurrency(e.target.value)}>
              {CURRENCIES.map((c) => <option key={c}>{c}</option>)}
            </select>
            <Button type="submit" variant="secondary" disabled={send.isPending}>Imposta prezzo</Button>
            <Button variant="secondary" onClick={() => send.mutate({ method: 'PUT', path: `/plans/${plan.id}/active`, body: { active: !plan.active } })}>
              {plan.active ? 'Disattiva' : 'Riattiva'}
            </Button>
          </form>
        )}
        <Button variant="secondary" aria-expanded={showHistory} onClick={() => setShowHistory(!showHistory)}>Storico prezzi</Button>
      </div>
      {send.error && <Alert>{describe(send.error)}</Alert>}
      {showHistory && (
        <Loaded query={history}>
          {(rows) => (
            <Table headers={['Prezzo', 'Dal', 'Al', 'Autore']}>
              {rows.map((r) => (
                <tr key={`${r.currency}${r.valid_from}`}>
                  <td className="tabular-nums">{money(r.amount, r.currency)}</td>
                  <td>{new Date(r.valid_from).toLocaleString('it-IT')}</td>
                  <td>{r.valid_to ? new Date(r.valid_to).toLocaleString('it-IT') : 'in vigore'}</td>
                  <td>{r.created_by_name}</td>
                </tr>
              ))}
            </Table>
          )}
        </Loaded>
      )}
    </div>
  );
}
