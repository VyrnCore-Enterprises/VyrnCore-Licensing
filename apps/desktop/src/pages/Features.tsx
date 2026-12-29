import { useState } from 'react';
import { describe, useApp } from '../api/client';
import type { Feature } from '../api/engine';
import { useGet, useSend } from '../api/hooks';
import { Alert, Badge, Button, Card } from '../ds';
import { Loaded, TextInput } from '../ds/forms';

const empty = { key: '', name: '', limit: '' };

export function Features({ productId }: { productId: string }) {
  const { can } = useApp();
  const features = useGet<Feature[]>(`/features?product_id=${productId}`);
  const send = useSend();
  const [form, setForm] = useState(empty);
  const writable = can('catalog.write');
  return (
    <Card title="Funzionalità incluse (entitlement)">
      <p className="mb-3 text-sm text-muted">Chi compra il prodotto riceve «access» e queste funzionalità. Le modifiche valgono per gli acquisti successivi.</p>
      <Loaded query={features}>
        {(rows) => (
          <ul className="space-y-2 text-sm">
            {rows.map((f) => (
              <li key={f.id} className="flex flex-wrap items-center gap-3">
                <span className="font-mono text-xs">{f.key}</span>
                <span>{f.name}</span>
                {f.limit_value && <Badge tone="accent">limite {f.limit_value} per unità</Badge>}
                {!f.active && <Badge>Disattivata</Badge>}
                {writable && (
                  <Button variant="secondary" onClick={() => send.mutate({ method: 'PUT', path: `/features/${f.id}/active`, body: { active: !f.active } })}>
                    {f.active ? 'Disattiva' : 'Riattiva'}
                  </Button>
                )}
              </li>
            ))}
          </ul>
        )}
      </Loaded>
      {writable && (
        <form
          className="mt-4 flex flex-wrap items-end gap-3"
          onSubmit={(e) => {
            e.preventDefault();
            send.mutate(
              { method: 'POST', path: '/features', body: { product_id: productId, key: form.key, name: form.name, limit_value: form.limit ? Number(form.limit) : null } },
              { onSuccess: () => setForm(empty) },
            );
          }}
        >
          <TextInput label="Codice funzionalità" required pattern="[a-z][a-z0-9_.]+" maxLength={64} value={form.key} onChange={(key) => setForm({ ...form, key: key.toLowerCase() })} />
          <TextInput label="Descrizione funzionalità" required maxLength={100} value={form.name} onChange={(name) => setForm({ ...form, name })} />
          <TextInput label="Limite (facoltativo)" type="number" min={1} value={form.limit} onChange={(limit) => setForm({ ...form, limit })} />
          <Button type="submit" variant="secondary" disabled={send.isPending}>Aggiungi funzionalità</Button>
        </form>
      )}
      {send.error && <Alert>{describe(send.error)}</Alert>}
    </Card>
  );
}
