import { useState } from 'react';
import { Link, useParams } from 'react-router';
import { describe, useApp } from '../api/client';
import type { CustomerSummary, Product } from '../api/commerce';
import { type Entitlement, type License, type LicenseDetail as Detail, date, dateTime, engineLabels } from '../api/engine';
import { useGet, usePages, useSend } from '../api/hooks';
import { Alert, Badge, Button, Card, PageHeader, Table, Empty, CreatePanel } from '../ds';
import { ConfirmButton } from '../ds/actions';
import { Loaded, SelectInput, TextInput, Paged, SearchInput } from '../ds/forms';

const tone = (status: string) => (status === 'active' ? 'success' : status === 'revoked' ? 'danger' : 'neutral');

export function LicenseTable({ rows }: { rows: License[] }) {
  if (rows.length === 0) return <Empty>Nessuna licenza.</Empty>;
  return (
    <Table headers={['Prodotto', 'Cliente', 'Chiave', 'Stato', 'Attivazioni', 'Scadenza']}>
      {rows.map((l) => (
        <tr key={l.id}>
          <td><Link className="text-cyan hover:underline" to={`/licenses/${l.id}`}>{l.product_name}</Link></td>
          <td>{l.customer_name}</td>
          <td className="font-mono text-xs">{l.key_hint ? `…${l.key_hint}` : 'da generare'}</td>
          <td><Badge tone={tone(l.status)}>{engineLabels[l.status]}</Badge></td>
          <td className="tabular-nums">{l.active_activations} / {l.max_activations}</td>
          <td>{date(l.expires_at)}</td>
        </tr>
      ))}
    </Table>
  );
}

export function EntitlementTable({ rows, showCustomer = true }: { rows: Entitlement[]; showCustomer?: boolean }) {
  const { can } = useApp();
  const send = useSend();
  if (rows.length === 0) return <Empty>Nessun diritto.</Empty>;
  return (
    <>
      <Table headers={[...(showCustomer ? ['Cliente'] : []), 'Prodotto', 'Funzionalità', 'Limite', 'Origine', 'Validità', '']}>
        {rows.map((e) => (
          <tr key={e.id}>
            {showCustomer && <td>{e.customer_name}</td>}
            <td>{e.product_name}</td>
            <td className="font-mono text-xs">{e.feature_key}</td>
            <td className="tabular-nums">{e.limit_value ?? '—'}</td>
            <td>{engineLabels[e.source]}</td>
            <td><Badge tone={e.valid ? 'success' : 'neutral'}>{e.valid ? `fino a: ${date(e.valid_until)}` : 'Non valido'}</Badge></td>
            <td>
              {e.valid && can('licenses.write') && (
                <ConfirmButton confirm="Conferma revoca" onConfirm={() => send.mutate({ method: 'PUT', path: `/entitlements/${e.id}/revoke`, body: {} })}>Revoca</ConfirmButton>
              )}
            </td>
          </tr>
        ))}
      </Table>
      {send.error && <Alert>{describe(send.error)}</Alert>}
    </>
  );
}

export function Licenses() {
  const { can } = useApp();
  const [q, setQ] = useState('');
  const licenses = usePages<License>(`/licenses?q=${encodeURIComponent(q)}`);
  const [who, setWho] = useState('');
  const entitlements = usePages<Entitlement>(`/entitlements?q=${encodeURIComponent(who)}`);
  return (
    <>
      <PageHeader title="Licenze" description="La validità è decisa dal server. Le funzionalità di un prodotto si definiscono nella sua scheda." />
      <div className="space-y-4">
        <Card title="Licenze">
          <div className="mb-4">
            <SearchInput label="Cerca per cliente, prodotto o ultime cifre della chiave" value={q} onChange={setQ} />
          </div>
          <Paged query={licenses}>{(rows) => <LicenseTable rows={rows} />}</Paged>
        </Card>
        {can('licenses.write') && can('customers.read') && can('catalog.read') && <Issue />}
        <Card title="Diritti di utilizzo (entitlement)">
          <div className="mb-4">
            <SearchInput label="Cerca per cliente, prodotto o funzionalità" value={who} onChange={setWho} />
          </div>
          <Paged query={entitlements}>{(rows) => <EntitlementTable rows={rows} />}</Paged>
        </Card>
      </div>
    </>
  );
}

function Issue() {
  const customers = useGet<CustomerSummary[]>('/customers');
  const products = useGet<Product[]>('/products');
  const send = useSend();
  const [customer, setCustomer] = useState('');
  const [product, setProduct] = useState('');
  const [seats, setSeats] = useState('1');
  const [expiry, setExpiry] = useState('');
  return (
    <CreatePanel title="Emetti licenza manuale">
      <p className="mb-3 text-sm text-muted">Fuori da un ordine: sostituzioni, partner, uso interno. Resta nell’audit.</p>
      <form
        className="grid items-end gap-4 sm:grid-cols-4"
        onSubmit={(e) => {
          e.preventDefault();
          send.mutate({
            method: 'POST',
            path: '/licenses',
            body: { customer_id: customer, product_id: product, max_activations: Number(seats), expires_at: expiry ? new Date(`${expiry}T23:59:59`).toISOString() : null },
          });
        }}
      >
        <SelectInput label="Cliente" required value={customer} onChange={setCustomer} options={[['', 'Scegli…'], ...(customers.data ?? []).filter((c) => c.status === 'active').map((c): [string, string] => [c.id, c.name])]} />
        <SelectInput label="Prodotto" required value={product} onChange={setProduct} options={[['', 'Scegli…'], ...(products.data ?? []).filter((p) => p.product_type !== 'bundle').map((p): [string, string] => [p.id, p.name])]} />
        <TextInput label="Dispositivi" type="number" min={1} max={100000} required value={seats} onChange={setSeats} />
        <TextInput label="Scadenza (facoltativa)" type="date" value={expiry} onChange={setExpiry} />
        <div><Button type="submit" variant="secondary" disabled={send.isPending}>Emetti licenza</Button></div>
        {send.error && <Alert>{describe(send.error)}</Alert>}
      </form>
    </CreatePanel>
  );
}

export function LicenseDetail() {
  const { id = '' } = useParams();
  const query = useGet<Detail>(`/licenses/${id}`);
  return <Loaded query={query}>{(license) => <Manage license={license} />}</Loaded>;
}

function Manage({ license: l }: { license: Detail }) {
  const { can } = useApp();
  const send = useSend();
  const generate = useSend<{ key: string }>();
  const [reason, setReason] = useState('');
  const writable = can('licenses.write') && l.status !== 'revoked';
  const set = (status: string) => send.mutate({ method: 'PUT', path: `/licenses/${l.id}/status`, body: { status, reason } });
  const makeKey = () => generate.mutate({ method: 'POST', path: `/licenses/${l.id}/key`, body: {} });
  const error = send.error ?? generate.error;

  return (
    <>
      <PageHeader back={{ to: '/licenses', label: 'Licenze' }} title={`Licenza ${l.product_name}`} description={l.customer_name} />
      <div className="space-y-4">
        <Card>
          <div className="flex flex-wrap items-center gap-3 text-sm">
            <Badge tone={tone(l.status)}>{engineLabels[l.status]}</Badge>
            <span>Attivazioni {l.active_activations} / {l.max_activations}</span>
            <span className="text-muted">Scadenza: {date(l.expires_at)}</span>
            <span className="font-mono text-xs text-muted">{l.key_hint ? `…${l.key_hint}` : 'nessuna chiave'}</span>
          </div>
          {generate.data && (
            <Alert tone="success">
              Chiave: <code className="font-mono select-all">{generate.data.key}</code>. Copiala ora: non sarà più visibile.
            </Alert>
          )}
          {writable && (
            <div className="mt-4 flex flex-wrap items-end gap-3 border-t border-line pt-4">
              {l.key_hint
                ? <ConfirmButton confirm="Conferma: la vecchia smette di funzionare" onConfirm={makeKey}>Rigenera chiave</ConfirmButton>
                : <Button onClick={makeKey}>Genera chiave</Button>}
              {l.status === 'suspended'
                ? <Button variant="secondary" onClick={() => set('active')}>Riattiva</Button>
                : <Button variant="secondary" onClick={() => set('suspended')}>Sospendi</Button>}
              <TextInput label="Motivo della revoca" maxLength={500} value={reason} onChange={setReason} />
              <ConfirmButton confirm="Conferma revoca definitiva" onConfirm={() => set('revoked')}>Revoca</ConfirmButton>
            </div>
          )}
          {error && <Alert>{describe(error)}</Alert>}
        </Card>
        <Card title="Dispositivi">
          {l.activations.length === 0 ? <Empty>Nessuna attivazione.</Empty> : (
            <Table headers={['Dispositivo', 'Ultimo contatto', 'Stato', '']}>
              {l.activations.map((a) => (
                <tr key={a.id}>
                  <td>{a.device_name || a.device_id}</td>
                  <td>{dateTime(a.last_seen_at)}</td>
                  <td>{a.deactivated_at ? 'Disattivato' : 'Attivo'}</td>
                  <td>
                    {!a.deactivated_at && can('licenses.write') && (
                      <ConfirmButton confirm="Conferma" onConfirm={() => send.mutate({ method: 'PUT', path: `/activations/${a.id}/release`, body: {} })}>Libera posto</ConfirmButton>
                    )}
                  </td>
                </tr>
              ))}
            </Table>
          )}
        </Card>
        <Card title="Storico utilizzi">
          <ol className="space-y-1 text-sm">
            {l.events.map((e, i) => (
              <li key={i}>{engineLabels[e.event] ?? e.event} <span className="text-muted">{dateTime(e.occurred_at)}</span></li>
            ))}
          </ol>
        </Card>
      </div>
    </>
  );
}
