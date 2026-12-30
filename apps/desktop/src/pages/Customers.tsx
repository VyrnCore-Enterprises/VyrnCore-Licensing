import { type FormEvent, useState } from 'react';
import { Link, useNavigate, useParams } from 'react-router';
import { describe, useApp } from '../api/client';
import { type Customer, type CustomerSummary, type OrderSummary, labels, money } from '../api/commerce';
import { useGet, usePages, useSend } from '../api/hooks';
import { Alert, Badge, OrderBadge, Button, Card, Field, PageHeader, Table, inputClass, Empty, CreatePanel } from '../ds';
import { Loaded, SelectInput, TextInput, SearchInput, Paged } from '../ds/forms';
import { CustomerRecords } from './CustomerRecords';
import { WebsiteAccount } from './Integrations';

type Body = Omit<Customer, 'id' | 'version'> & { version?: number };

const empty: Body = {
  kind: 'company', name: '', email: '', phone: '', vat_number: '', tax_code: '', notes: '',
  external_ref: '', status: 'active', addresses: [],
};
const emptyAddress = { kind: 'billing', line1: '', postal_code: '', city: '', province: '', country: 'IT' };

export function Customers() {
  const { can } = useApp();
  const [q, setQ] = useState('');
  const customers = usePages<CustomerSummary>(`/customers?q=${encodeURIComponent(q)}`);
  const send = useSend<{ id: string }>();
  const navigate = useNavigate();

  return (
    <>
      <PageHeader title="Clienti" description="Persone e aziende." />
      <div className="space-y-4">
        {can('customers.write') && (
          <CreatePanel title="Nuovo cliente">
            <CustomerForm
              initial={empty}
              submitLabel="Crea cliente"
              pending={send.isPending}
              error={send.error}
              onSubmit={(body) => send.mutate({ method: 'POST', path: '/customers', body }, { onSuccess: ({ id }) => navigate(`/customers/${id}`) })}
            />
          </CreatePanel>
        )}
        <Card title="Anagrafiche">
          <SearchInput label="Cerca per nome, email o P.IVA" value={q} onChange={setQ} />
          <div className="mt-4">
            <Paged query={customers}>
              {(rows) => (
                <>
                  <Table headers={['Nome', 'Tipo', 'Email', 'P.IVA', 'Stato']}>
                    {rows.map((c) => (
                      <tr key={c.id}>
                        <td><Link className="text-cyan hover:underline" to={`/customers/${c.id}`}>{c.name}</Link></td>
                        <td>{labels[c.kind]}</td>
                        <td>{c.email}</td>
                        <td>{c.vat_number}</td>
                        <td><Badge tone={c.status === 'active' ? 'success' : 'neutral'}>{labels[c.status]}</Badge></td>
                      </tr>
                    ))}
                  </Table>
                  {rows.length === 0 && <Empty>Nessun cliente.</Empty>}
                </>
              )}
            </Paged>
          </div>
        </Card>
      </div>
    </>
  );
}

function CustomerForm({
  initial, submitLabel, pending, error, readOnly = false, onSubmit,
}: {
  initial: Body;
  submitLabel: string;
  pending: boolean;
  error: unknown;
  readOnly?: boolean;
  onSubmit: (body: Body) => void;
}) {
  const [form, setForm] = useState(initial);
  const set = (key: keyof Body) => (value: string) => setForm({ ...form, [key]: value });
  const address = (index: number, key: keyof typeof emptyAddress) => (value: string) =>
    setForm({ ...form, addresses: form.addresses.map((a, i) => (i === index ? { ...a, [key]: value } : a)) });

  function submit(event: FormEvent) {
    event.preventDefault();
    onSubmit(form);
  }

  return (
    <form onSubmit={submit}>
      <fieldset disabled={readOnly} className="grid gap-4 sm:grid-cols-2">
        <SelectInput label="Tipo di cliente" value={form.kind} onChange={set('kind')} options={[['company', 'Azienda'], ['person', 'Persona fisica']]} />
        <TextInput label={form.kind === 'company' ? 'Ragione sociale' : 'Nome e cognome'} required maxLength={200} value={form.name} onChange={set('name')} />
        <TextInput label="Email" type="email" value={form.email} onChange={set('email')} />
        <TextInput label="Telefono" maxLength={40} value={form.phone} onChange={set('phone')} />
        <TextInput label="Partita IVA" maxLength={32} value={form.vat_number} onChange={set('vat_number')} />
        <TextInput label="Codice fiscale" maxLength={32} value={form.tax_code} onChange={set('tax_code')} />
        <TextInput label="Riferimento CRM" maxLength={100} value={form.external_ref} onChange={set('external_ref')} />
        <SelectInput label="Stato" value={form.status} onChange={set('status')} options={[['active', 'Attivo'], ['archived', 'Archiviato']]} />
        {form.addresses.map((a, i) => (
          <fieldset key={i} className="grid gap-3 rounded-lg border border-line p-3 sm:col-span-2 sm:grid-cols-3">
            <legend className="px-1 text-sm text-muted">Indirizzo {i + 1}</legend>
            <SelectInput label="Uso" value={a.kind} onChange={address(i, 'kind')} options={['billing', 'shipping', 'registered'].map((k) => [k, labels[k]])} />
            <TextInput label="Via e numero" required value={a.line1} onChange={address(i, 'line1')} />
            <TextInput label="CAP" value={a.postal_code} onChange={address(i, 'postal_code')} />
            <TextInput label="Città" required value={a.city} onChange={address(i, 'city')} />
            <TextInput label="Provincia" value={a.province} onChange={address(i, 'province')} />
            <TextInput label="Paese (ISO)" required pattern="[A-Z]{2}" maxLength={2} value={a.country} onChange={(v) => address(i, 'country')(v.toUpperCase())} />
            <div>
              <Button variant="danger" onClick={() => setForm({ ...form, addresses: form.addresses.filter((_, x) => x !== i) })}>Rimuovi indirizzo</Button>
            </div>
          </fieldset>
        ))}
        <div className="sm:col-span-2">
          <Button variant="secondary" onClick={() => setForm({ ...form, addresses: [...form.addresses, emptyAddress] })}>Aggiungi indirizzo</Button>
        </div>
        <div className="sm:col-span-2">
          <Field label="Note interne">
            {(id) => <textarea id={id} rows={3} maxLength={5000} className={inputClass} value={form.notes} onChange={(e) => set('notes')(e.target.value)} />}
          </Field>
        </div>
        <div className="space-y-3 sm:col-span-2">
          {error ? <Alert>{describe(error)}</Alert> : null}
          {!readOnly && <Button type="submit" disabled={pending}>{submitLabel}</Button>}
        </div>
      </fieldset>
    </form>
  );
}

export function CustomerDetail() {
  const { id = '' } = useParams();
  const { can } = useApp();
  const customer = useGet<Customer>(`/customers/${id}`);
  const orders = useGet<OrderSummary[]>(`/orders?customer_id=${id}`, can('orders.read'));
  const send = useSend();
  const erase = useSend();
  const [confirming, setConfirming] = useState(false);

  return (
    <Loaded query={customer}>
      {({ id: _, ...fields }) => {
        const anonymised = fields.status === 'anonymised';
        return (
          <>
            <PageHeader back={{ to: '/customers', label: 'Clienti' }} title={fields.name} description={labels[fields.kind]} />
            <div className="space-y-4">
              <Card title="Anagrafica">
                <CustomerForm
                  key={fields.version}
                  initial={fields}
                  submitLabel="Salva cliente"
                  readOnly={anonymised || !can('customers.write')}
                  pending={send.isPending}
                  error={send.error}
                  onSubmit={(body) => send.mutate({ method: 'PUT', path: `/customers/${id}`, body })}
                />
              </Card>
              {can('orders.read') && (
                <Card title="Storico ordini">
                  <Loaded query={orders}>
                    {(rows) =>
                      rows.length === 0 ? (
                        <p className="text-sm text-muted">Nessun ordine.</p>
                      ) : (
                        <Table headers={['Numero', 'Data', 'Stato', 'Totale']} numeric={['Totale']}>
                          {rows.map((o) => (
                            <tr key={o.id}>
                              <td><Link className="text-cyan hover:underline" to={`/orders/${o.id}`}>{o.number}</Link></td>
                              <td>{new Date(o.created_at).toLocaleDateString('it-IT')}</td>
                              <td><OrderBadge status={o.status} /></td>
                              <td className="text-right tabular-nums">{money(o.total, o.currency)}</td>
                            </tr>
                          ))}
                        </Table>
                      )
                    }
                  </Loaded>
                </Card>
              )}
              {!anonymised && <WebsiteAccount customerId={id} />}
              <CustomerRecords customerId={id} />
              {!anonymised && can('customers.write') && can('settings.write') && (
                <Card title="Cancellazione dati (GDPR)">
                  <p className="mb-3 text-sm text-muted">
                    Elimina per sempre i dati personali di questa anagrafica. Gli ordini conservano l’intestazione per obbligo contabile.
                  </p>
                  {confirming ? (
                    <div className="flex flex-wrap items-center gap-3">
                      <span className="text-sm">L’operazione non si può annullare.</span>
                      <Button variant="danger" disabled={erase.isPending} onClick={() => erase.mutate({ method: 'POST', path: `/customers/${id}/anonymise`, body: {} })}>Conferma cancellazione</Button>
                      <Button variant="secondary" onClick={() => setConfirming(false)}>Indietro</Button>
                    </div>
                  ) : (
                    <Button variant="danger" onClick={() => setConfirming(true)}>Anonimizza cliente</Button>
                  )}
                  {erase.error && <Alert>{describe(erase.error)}</Alert>}
                </Card>
              )}
            </div>
          </>
        );
      }}
    </Loaded>
  );
}
