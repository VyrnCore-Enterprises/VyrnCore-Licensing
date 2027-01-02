import { type FormEvent, useState } from 'react';
import { describe } from '../api/client';
import { type Category, DECIMAL_PATTERN, type Product, decimalInput, labels, trimZeros } from '../api/commerce';
import { Alert, Button, Field, inputClass } from '../ds';
import { SelectInput, TextInput } from '../ds/forms';

export type ProductBody = Omit<Product, 'id' | 'version'> & { version?: number };

export const emptyProduct: ProductBody = {
  sku: '', name: '', description: '', category_id: null, product_type: 'software', status: 'draft',
  available: true, product_version: '', documentation_url: '', website_visible: false, vat_rate: null,
};

const types = ['software', 'saas', 'digital_license', 'it_service', 'ai_service', 'bundle'];

export function ProductForm({
  initial,
  categories,
  submitLabel,
  pending,
  error,
  readOnly = false,
  onSubmit,
}: {
  initial: ProductBody;
  categories: Category[];
  submitLabel: string;
  pending: boolean;
  error: unknown;
  readOnly?: boolean;
  onSubmit: (body: ProductBody) => void;
}) {
  const [form, setForm] = useState({ ...initial, vat_rate: initial.vat_rate ? trimZeros(initial.vat_rate) : initial.vat_rate });
  const set = <K extends keyof ProductBody>(key: K) => (value: ProductBody[K]) => setForm({ ...form, [key]: value });
  const editing = initial.version !== undefined;

  function submit(event: FormEvent) {
    event.preventDefault();
    onSubmit({ ...form, vat_rate: form.vat_rate ? decimalInput(form.vat_rate) : null });
  }

  return (
    <form onSubmit={submit}>
      <fieldset disabled={readOnly} className="grid gap-4 sm:grid-cols-2">
        <TextInput label="SKU" required disabled={editing} maxLength={64} pattern="[A-Z0-9][A-Z0-9._\-]+" hint="Maiuscole, cifre, punto, trattino. Non modificabile." value={form.sku} onChange={(v) => set('sku')(v.toUpperCase())} />
        <TextInput label="Nome prodotto" required maxLength={200} value={form.name} onChange={set('name')} />
        <SelectInput label="Tipologia" value={form.product_type} onChange={set('product_type')} options={types.map((t) => [t, labels[t]])} />
        <SelectInput label="Stato" value={form.status} onChange={set('status')} options={['draft', 'active', 'archived'].map((s) => [s, labels[s]])} />
        <SelectInput label="Categoria" value={form.category_id ?? ''} onChange={(v) => set('category_id')(v || null)} options={[['', 'Nessuna'], ...categories.map((c): [string, string] => [c.id, c.name])]} />
        <TextInput label="Aliquota IVA (%)" hint="Vuoto: quella predefinita." pattern={DECIMAL_PATTERN} value={form.vat_rate ?? ''} onChange={(v) => set('vat_rate')(v || null)} />
        <TextInput label="Versione prodotto" maxLength={50} value={form.product_version} onChange={set('product_version')} />
        <TextInput label="Documentazione (https)" type="url" maxLength={500} value={form.documentation_url} onChange={set('documentation_url')} />
        <div className="sm:col-span-2">
          <Field label="Descrizione">
            {(id) => <textarea id={id} rows={3} maxLength={10000} className={inputClass} value={form.description} onChange={(e) => set('description')(e.target.value)} />}
          </Field>
        </div>
        <label className="flex items-center gap-2 text-sm">
          <input type="checkbox" checked={form.available} onChange={(e) => set('available')(e.target.checked)} /> Disponibile alla vendita
        </label>
        <label className="flex items-center gap-2 text-sm">
          <input type="checkbox" checked={form.website_visible} onChange={(e) => set('website_visible')(e.target.checked)} /> Visibile sul sito
        </label>
        <div className="space-y-3 sm:col-span-2">
          {error ? <Alert>{describe(error)}</Alert> : null}
          {!readOnly && <Button type="submit" disabled={pending}>{submitLabel}</Button>}
        </div>
      </fieldset>
    </form>
  );
}
