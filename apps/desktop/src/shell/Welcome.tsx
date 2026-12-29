import { useQuery, useQueryClient } from '@tanstack/react-query';
import { type FormEvent, useState } from 'react';
import { describe } from '../api/client';
import type { Connection, Desktop, Session } from '../api/session';
import { Alert, Button } from '../ds';
import { TextInput } from '../ds/forms';

export function Centered({ children }: { children: React.ReactNode }) {
  return (
    <div className="grid min-h-screen place-items-center bg-[radial-gradient(60rem_30rem_at_50%_-10%,#1b2b4a_0%,transparent_70%)] p-6">
      <div className="w-full max-w-sm">{children}</div>
    </div>
  );
}

export function Login({ session, onSignedIn, error }: { session: Session; onSignedIn: () => void; error: unknown }) {
  const [busy, setBusy] = useState(false);
  const [failure, setFailure] = useState<unknown>(error);
  const [chosen, setConfiguring] = useState<boolean | null>(null);
  // A freshly installed application may not know its server yet: ask for it straight away.
  const connection = useQuery({
    queryKey: ['connection'],
    queryFn: () => session.desktop!.connection(),
    enabled: session.desktop !== undefined,
  });
  const configuring = chosen ?? connection.data?.api_url === '';

  async function signIn() {
    setBusy(true);
    setFailure(null);
    try {
      await session.signIn();
      onSignedIn();
    } catch (e) {
      setFailure(e);
    } finally {
      setBusy(false);
    }
  }

  return (
    <Centered>
      <div className="rounded-xl border border-line bg-surface p-7 shadow-2xl shadow-black/40">
        <span aria-hidden className="mb-5 grid size-12 place-items-center rounded-xl bg-gradient-to-br from-cyan to-accent-strong font-display text-2xl font-bold text-ink">V</span>
        <h1 className="text-2xl font-semibold">VyrnCore Commerce</h1>
        <p className="mt-1 mb-6 text-sm text-muted">Gestionale riservato al personale autorizzato.</p>
        {failure ? <div className="mb-4"><Alert>{describe(failure)}</Alert></div> : null}
        {configuring && session.desktop ? (
          <ConnectionForm desktop={session.desktop} onDone={() => setConfiguring(false)} />
        ) : (
          <>
            <Button className="w-full" onClick={signIn} disabled={busy}>
              {busy ? 'Completa l’accesso nel browser…' : 'Accedi con VyrnCore Identity'}
            </Button>
            {session.desktop && (
              <button type="button" onClick={() => setConfiguring(true)} className="mt-4 w-full text-center text-sm text-muted hover:text-text">
                Configura il server
              </button>
            )}
          </>
        )}
      </div>
      <p className="mt-4 text-center text-xs text-muted">© VyrnCore S.r.l.s.</p>
    </Centered>
  );
}

function ConnectionForm({ desktop, onDone }: { desktop: Desktop; onDone: () => void }) {
  const current = useQuery({ queryKey: ['connection'], queryFn: () => desktop.connection() });
  if (current.error) return <Alert>{describe(current.error)}</Alert>;
  return current.data ? <Fields desktop={desktop} initial={current.data} onDone={onDone} /> : null;
}

function Fields({ desktop, initial, onDone }: { desktop: Desktop; initial: Connection; onDone: () => void }) {
  const [form, setForm] = useState(initial);
  const [failure, setFailure] = useState<unknown>(null);
  const client = useQueryClient();
  const set = (key: keyof Connection) => (value: string) => setForm({ ...form, [key]: value });

  async function save(event: FormEvent) {
    event.preventDefault();
    try {
      await desktop.setConnection(form);
      client.setQueryData(['connection'], form);
      await client.invalidateQueries({ queryKey: ['server'] });
      onDone();
    } catch (e) {
      setFailure(e);
    }
  }

  return (
    <form onSubmit={save} className="space-y-4">
      <TextInput label="Indirizzo del server Commerce" required value={form.api_url} onChange={set('api_url')} />
      <TextInput label="Indirizzo del servizio di accesso" required value={form.issuer} onChange={set('issuer')} />
      <TextInput label="Identificativo dell’applicazione" required value={form.client_id} onChange={set('client_id')} />
      <p className="text-xs text-muted">Servono indirizzi https. Il semplice http è accettato solo per un server su questo computer.</p>
      {failure ? <Alert>{describe(failure)}</Alert> : null}
      <div className="flex flex-wrap gap-2">
        <Button type="submit">Salva</Button>
        <Button variant="secondary" onClick={onDone}>Annulla</Button>
        <Button variant="secondary" onClick={() => setForm({ api_url: 'http://127.0.0.1:8080', issuer: 'http://127.0.0.1:8090', client_id: 'commerce-desktop' })}>
          Server su questo PC
        </Button>
      </div>
    </form>
  );
}
