import { useState } from 'react';
import { describe, useApp } from '../api/client';
import { dateTime } from '../api/engine';
import { useGet, useSend } from '../api/hooks';
import { Alert, Badge, Button, Card, PageHeader, Table } from '../ds';
import { ConfirmButton } from '../ds/actions';
import { Loaded, TextInput } from '../ds/forms';

interface Status {
  payment_provider: string | null;
  test_mode: boolean;
  public_api: boolean;
}
interface Endpoint {
  id: string;
  url: string;
  active: boolean;
}
interface Delivery {
  id: string;
  url: string;
  event_type: string;
  created_at: string;
  attempts: number;
  next_attempt_at: string | null;
  delivered_at: string | null;
  last_error: string;
}

export function Integrations() {
  const { can } = useApp();
  const status = useGet<Status>('/integrations');
  const endpoints = useGet<Endpoint[]>('/webhook-endpoints');
  const deliveries = useGet<Delivery[]>('/webhook-deliveries');
  const create = useSend<{ secret: string }>();
  const send = useSend();
  const [url, setUrl] = useState('');
  const writable = can('settings.write');

  return (
    <>
      <PageHeader title="Integrazioni" description="Sito web, pagamenti e notifiche. Le credenziali si configurano sul server, non qui." />
      <div className="max-w-6xl space-y-4">
        <Card title="Stato">
          <Loaded query={status}>
            {(s) => (
              <ul className="space-y-2 text-sm">
                <li className="flex flex-wrap items-center gap-2">
                  Pagamenti con carta:
                  {s.payment_provider ? (
                    <Badge tone={s.test_mode ? 'accent' : 'success'}>{s.payment_provider} · {s.test_mode ? 'modalità di prova' : 'reale'}</Badge>
                  ) : (
                    <Badge>non configurati</Badge>
                  )}
                </li>
                <li className="flex flex-wrap items-center gap-2">
                  API per i clienti del sito:
                  <Badge tone={s.public_api ? 'success' : 'neutral'}>{s.public_api ? 'attiva' : 'non configurata'}</Badge>
                </li>
              </ul>
            )}
          </Loaded>
        </Card>
        <Card title="Webhook verso il sito">
          <Loaded query={endpoints}>
            {(rows) => (
              <ul className="space-y-2 text-sm">
                {rows.map((e) => (
                  <li key={e.id} className="flex flex-wrap items-center gap-3">
                    <span className="font-mono text-xs break-all">{e.url}</span>
                    {!e.active && <Badge>Disattivato</Badge>}
                    {writable && (
                      <Button variant="secondary" onClick={() => send.mutate({ method: 'PUT', path: `/webhook-endpoints/${e.id}/active`, body: { active: !e.active } })}>
                        {e.active ? 'Disattiva' : 'Riattiva'}
                      </Button>
                    )}
                  </li>
                ))}
                {rows.length === 0 && <li className="text-muted">Nessun destinatario.</li>}
              </ul>
            )}
          </Loaded>
          {writable && (
            <form
              className="mt-4 flex flex-wrap items-end gap-3"
              onSubmit={(e) => {
                e.preventDefault();
                create.mutate({ method: 'POST', path: '/webhook-endpoints', body: { url } }, { onSuccess: () => setUrl('') });
              }}
            >
              <TextInput label="Indirizzo del destinatario" type="url" required maxLength={500} value={url} onChange={setUrl} />
              <Button type="submit" variant="secondary" disabled={create.isPending}>Aggiungi destinatario</Button>
            </form>
          )}
          {create.data && (
            <Alert tone="success">
              Segreto di firma: <code className="font-mono break-all select-all">{create.data.secret}</code>. Copialo ora: non sarà più visibile.
            </Alert>
          )}
          {(create.error ?? send.error) && <Alert>{describe(create.error ?? send.error)}</Alert>}
        </Card>
        <Card title="Ultime consegne">
          <Loaded query={deliveries}>
            {(rows) =>
              rows.length === 0 ? (
                <p className="text-sm text-muted">Nessun evento.</p>
              ) : (
                <Table headers={['Quando', 'Evento', 'Destinatario', 'Esito', '']}>
                  {rows.map((d) => (
                    <tr key={d.id}>
                      <td className="whitespace-nowrap">{dateTime(d.created_at)}</td>
                      <td className="font-mono text-xs">{d.event_type}</td>
                      <td className="text-xs break-all">{d.url}</td>
                      <td>
                        {d.delivered_at ? <Badge tone="success">Consegnato</Badge>
                          : d.next_attempt_at ? <Badge>In coda ({d.attempts} tentativi)</Badge>
                          : <Badge tone="danger">Abbandonato</Badge>}
                        {d.last_error && !d.delivered_at && <span className="ml-2 text-xs text-muted">{d.last_error}</span>}
                      </td>
                      <td>
                        {writable && !d.delivered_at && (
                          <Button variant="secondary" onClick={() => send.mutate({ method: 'POST', path: `/webhook-deliveries/${d.id}/retry`, body: {} })}>Riprova</Button>
                        )}
                      </td>
                    </tr>
                  ))}
                </Table>
              )
            }
          </Loaded>
        </Card>
      </div>
    </>
  );
}

/** Which website account may see this customer's orders and licences. */
export function WebsiteAccount({ customerId }: { customerId: string }) {
  const { can } = useApp();
  const identity = useGet<{ subject: string | null }>(`/customers/${customerId}/identity`);
  const send = useSend();
  const [subject, setSubject] = useState('');
  const writable = can('customers.write') && can('settings.write');
  const link = (value: string | null) =>
    send.mutate({ method: 'PUT', path: `/customers/${customerId}/identity`, body: { subject: value } }, { onSuccess: () => setSubject('') });

  return (
    <Card title="Account sul sito">
      <Loaded query={identity}>
        {(data) =>
          data.subject ? (
            <div className="flex flex-wrap items-center gap-3 text-sm">
              <span>Collegato a <code className="font-mono">{data.subject}</code></span>
              {writable && <ConfirmButton confirm="Conferma scollegamento" onConfirm={() => link(null)}>Scollega</ConfirmButton>}
            </div>
          ) : (
            <>
              <p className="text-sm text-muted">Nessun account collegato.</p>
              {writable && (
                <form
                  className="mt-3 flex flex-wrap items-end gap-3"
                  onSubmit={(e) => {
                    e.preventDefault();
                    link(subject);
                  }}
                >
                  <TextInput label="Identificativo dell’account (sub)" required maxLength={255} value={subject} onChange={setSubject} />
                  <Button type="submit" variant="secondary" disabled={send.isPending}>Collega</Button>
                  <p className="basis-full text-xs text-muted">Chi usa quell’account vedrà ordini e licenze di questo cliente: verifica prima la sua identità.</p>
                </form>
              )}
            </>
          )
        }
      </Loaded>
      {send.error && <Alert>{describe(send.error)}</Alert>}
    </Card>
  );
}
