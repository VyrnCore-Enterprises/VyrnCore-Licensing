import { useState } from 'react';
import { Link, useNavigate, useParams } from 'react-router';
import { describe, useApp } from '../api/client';
import { type CustomerSummary, CURRENCIES, DECIMAL_PATTERN, type Product, decimalInput, money } from '../api/commerce';
import { type Contract, type ContractDetail as Detail, date, dateTime, engineLabels } from '../api/engine';
import { useGet, usePages, useSend } from '../api/hooks';
import { Alert, Badge, Button, Card, Field, PageHeader, Table, inputClass, Empty, CreatePanel } from '../ds';
import { Loaded, SelectInput, TextInput, Paged, SearchInput } from '../ds/forms';
import { Attachments } from './Attachments';

const state = (c: Contract) =>
  c.expired ? <Badge tone="danger">Scaduto</Badge>
    : <Badge tone={c.status === 'active' ? 'success' : 'neutral'}>{engineLabels[c.status]}</Badge>;

export function ContractTable({ rows }: { rows: Contract[] }) {
  if (rows.length === 0) return <Empty>Nessun contratto.</Empty>;
  return (
    <Table headers={['Numero', 'Titolo', 'Cliente', 'Stato', 'Scadenza', 'Valore']}>
      {rows.map((c) => (
        <tr key={c.id}>
          <td><Link className="text-cyan hover:underline" to={`/contracts/${c.id}`}>{c.number}</Link></td>
          <td>{c.title}</td>
          <td>{c.customer_name}</td>
          <td>{state(c)}</td>
          <td>{date(c.ends_on)}</td>
          <td className="text-right tabular-nums">{c.value ? money(c.value, c.currency) : '—'}</td>
        </tr>
      ))}
    </Table>
  );
}

export function Contracts() {
  const { can } = useApp();
  const [q, setQ] = useState('');
  const contracts = usePages<Contract>(`/contracts?q=${encodeURIComponent(q)}`);
  const send = useSend<{ id: string }>();
  const navigate = useNavigate();
  return (
    <>
      <PageHeader title="Contratti" />
      <div className="space-y-4">
        {can('contracts.write') && can('customers.read') && (
          <CreatePanel title="Nuovo contratto">
            <ContractForm
              submitLabel="Crea contratto"
              pending={send.isPending}
              error={send.error}
              onSubmit={(body) => send.mutate({ method: 'POST', path: '/contracts', body }, { onSuccess: ({ id }) => navigate(`/contracts/${id}`) })}
            />
          </CreatePanel>
        )}
        <Card>
          <div className="mb-4">
            <SearchInput label="Cerca per numero, titolo o cliente" value={q} onChange={setQ} />
          </div>
          <Paged query={contracts}>{(rows) => <ContractTable rows={rows} />}</Paged>
        </Card>
      </div>
    </>
  );
}

function ContractForm({
  initial, submitLabel, pending, error, onSubmit,
}: {
  initial?: Contract;
  submitLabel: string;
  pending: boolean;
  error: unknown;
  onSubmit: (body: unknown) => void;
}) {
  const { can } = useApp();
  const customers = useGet<CustomerSummary[]>('/customers', can('customers.read'));
  const products = useGet<Product[]>('/products', can('catalog.read'));
  const [form, setForm] = useState({
    customer_id: initial?.customer_id ?? '', product_id: initial?.product_id ?? '',
    title: initial?.title ?? '', terms: initial?.terms ?? '', starts_on: initial?.starts_on ?? '',
    ends_on: initial?.ends_on ?? '', value: initial?.value ?? '', currency: initial?.currency ?? 'EUR',
    status: initial?.status ?? 'draft', auto_renew: initial?.auto_renew ?? false,
    renewal_months: String(initial?.renewal_months ?? 12), note: '',
  });
  const set = (key: keyof typeof form) => (value: string) => setForm({ ...form, [key]: value });
  return (
    <form
      className="grid gap-4 sm:grid-cols-2"
      onSubmit={(e) => {
        e.preventDefault();
        onSubmit({
          ...form,
          product_id: form.product_id || null,
          ends_on: form.ends_on || null,
          value: form.value ? decimalInput(form.value) : null,
          renewal_months: Number(form.renewal_months),
          version: initial?.version ?? null,
        });
      }}
    >
      <TextInput label="Titolo" required maxLength={200} value={form.title} onChange={set('title')} />
      <SelectInput label="Cliente" required value={form.customer_id} onChange={set('customer_id')} options={[['', 'Scegli…'], ...(customers.data ?? []).map((c): [string, string] => [c.id, c.name])]} />
      <SelectInput label="Prodotto o servizio" value={form.product_id} onChange={set('product_id')} options={[['', 'Nessuno'], ...(products.data ?? []).map((p): [string, string] => [p.id, p.name])]} />
      <SelectInput label="Stato" value={form.status} onChange={set('status')} options={['draft', 'active', 'terminated'].map((s) => [s, engineLabels[s]])} />
      <TextInput label="Data di inizio" type="date" required value={form.starts_on} onChange={set('starts_on')} />
      <TextInput label="Data di scadenza" type="date" required={form.auto_renew} value={form.ends_on} onChange={set('ends_on')} />
      <TextInput label="Valore" inputMode="decimal" pattern={DECIMAL_PATTERN} value={form.value} onChange={set('value')} />
      <SelectInput label="Valuta" value={form.currency} onChange={set('currency')} options={CURRENCIES.map((c) => [c, c])} />
      <TextInput label="Durata del rinnovo (mesi)" type="number" min={1} max={120} required value={form.renewal_months} onChange={set('renewal_months')} />
      <label className="flex items-center gap-2 self-end text-sm"><input type="checkbox" checked={form.auto_renew} onChange={(e) => setForm({ ...form, auto_renew: e.target.checked })} /> Rinnovo automatico</label>
      <div className="sm:col-span-2">
        <Field label="Condizioni commerciali">
          {(id) => <textarea id={id} rows={5} maxLength={20000} className={inputClass} value={form.terms} onChange={(e) => set('terms')(e.target.value)} />}
        </Field>
      </div>
      {initial && <TextInput label="Motivo della modifica" maxLength={500} value={form.note} onChange={set('note')} />}
      <div className="space-y-3 sm:col-span-2">
        {error ? <Alert>{describe(error)}</Alert> : null}
        <Button type="submit" disabled={pending}>{submitLabel}</Button>
      </div>
    </form>
  );
}

export function ContractDetail() {
  const { id = '' } = useParams();
  const { can } = useApp();
  const contract = useGet<Detail>(`/contracts/${id}`);
  const save = useSend();
  const renew = useSend();
  const writable = can('contracts.write');
  return (
    <Loaded query={contract}>
      {(c) => (
        <>
          <PageHeader back={{ to: '/contracts', label: 'Contratti' }} title={c.title} description={`${c.number} · ${c.customer_name}`} />
          <div className="space-y-4">
            <Card>
              <div className="mb-4 flex flex-wrap items-center gap-3 text-sm">
                {state(c)}
                <span className="text-muted">Dal {date(c.starts_on)} al {date(c.ends_on)}</span>
                {writable && c.status === 'active' && c.ends_on && (
                  <Button variant="secondary" disabled={renew.isPending} onClick={() => renew.mutate({ method: 'POST', path: `/contracts/${id}/renew`, body: {} })}>
                    Rinnova di {c.renewal_months} mesi
                  </Button>
                )}
              </div>
              {renew.error && <Alert>{describe(renew.error)}</Alert>}
              {writable && c.status !== 'terminated' ? (
                <ContractForm key={c.version} initial={c} submitLabel="Salva contratto" pending={save.isPending} error={save.error} onSubmit={(body) => save.mutate({ method: 'PUT', path: `/contracts/${id}`, body })} />
              ) : (
                <p className="text-sm whitespace-pre-wrap">{c.terms || 'Nessuna condizione registrata.'}</p>
              )}
            </Card>
            <Attachments title="Allegati" files={c.attachments} writable={writable} uploadPath={`/contracts/${id}/assets`} downloadPath={(file) => `/contract-assets/${file}`} />
            <Card title="Storico revisioni">
              <ol className="space-y-1 text-sm">
                {c.revisions.map((r) => (
                  <li key={r.revision}>
                    Revisione {r.revision} <span className="text-muted">{dateTime(r.changed_at)} · {r.changed_by_name ?? 'Sistema'}{r.note && ` · ${r.note}`}</span>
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
