import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query';
import { type FormEvent, useState } from 'react';
import { type Settings, describe, useApp } from '../api/client';
import { trimZeros } from '../api/commerce';
import { Alert, Button, Card, Field, inputClass } from '../ds';

export function Company() {
  const { api } = useApp();
  const query = useQuery({ queryKey: ['settings'], queryFn: () => api<Settings>('GET', '/settings') });
  if (query.error) return <Alert>{describe(query.error)}</Alert>;
  if (!query.data) return <p className="text-sm text-muted">Caricamento…</p>;
  // Remount on every new version so the form always starts from stored data.
  return <CompanyForm key={query.data.version} stored={query.data} />;
}

function CompanyForm({ stored }: { stored: Settings }) {
  const { api, can } = useApp();
  const client = useQueryClient();
  const [form, setForm] = useState({ ...stored, default_vat_rate: trimZeros(stored.default_vat_rate) });
  const save = useMutation({
    mutationFn: () => api<Settings>('PUT', '/settings', form),
    onSuccess: (saved) => client.setQueryData(['settings'], saved),
  });
  const writable = can('settings.write');
  const text = (key: 'legal_name' | 'vat_number' | 'default_currency' | 'default_vat_rate') => ({
    value: form[key],
    disabled: !writable,
    className: inputClass,
    onChange: (e: { target: { value: string } }) => setForm({ ...form, [key]: e.target.value }),
  });

  function submit(event: FormEvent) {
    event.preventDefault();
    save.mutate();
  }

  return (
    <Card title="Dati commerciali">
      <form onSubmit={submit} className="grid gap-4 sm:grid-cols-2">
        <Field label="Ragione sociale">{(id) => <input id={id} maxLength={200} {...text('legal_name')} />}</Field>
        <Field label="Partita IVA">{(id) => <input id={id} maxLength={32} {...text('vat_number')} />}</Field>
        <Field label="Valuta predefinita" hint="Codice ISO 4217, es. EUR">
          {(id) => <input id={id} required pattern="[A-Z]{3}" maxLength={3} {...text('default_currency')} />}
        </Field>
        <Field label="Aliquota IVA predefinita (%)">
          {(id) => <input id={id} required inputMode="decimal" pattern="\d{1,3}(\.\d{1,4})?" {...text('default_vat_rate')} />}
        </Field>
        <div className="space-y-3 sm:col-span-2">
          {save.error && <Alert>{describe(save.error)}</Alert>}
          {writable ? (
            <Button type="submit" disabled={save.isPending}>Salva</Button>
          ) : (
            <p className="text-sm text-muted">Sola lettura.</p>
          )}
        </div>
      </form>
    </Card>
  );
}
