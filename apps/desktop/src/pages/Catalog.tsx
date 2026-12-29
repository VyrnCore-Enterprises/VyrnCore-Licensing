import { useState } from 'react';
import { Link, useNavigate } from 'react-router';
import { describe, useApp } from '../api/client';
import { type Category, type Product, labels } from '../api/commerce';
import { useGet, useSend } from '../api/hooks';
import { Alert, Badge, Button, Card, PageHeader, Table } from '../ds';
import { Loaded, TextInput } from '../ds/forms';
import { ProductForm, emptyProduct } from './ProductForm';

export function Catalog() {
  const { can } = useApp();
  const [q, setQ] = useState('');
  const [category, setCategory] = useState('');
  const products = useGet<Product[]>(`/products?q=${encodeURIComponent(q)}`);
  const categories = useGet<Category[]>('/categories');
  const send = useSend<{ id: string }>();
  const navigate = useNavigate();
  const writable = can('catalog.write');

  return (
    <>
      <PageHeader title="Catalogo" description="Prodotti, servizi e bundle." />
      <div className="max-w-5xl space-y-4">
        <Card title="Prodotti">
          <TextInput label="Cerca per nome o SKU" value={q} onChange={setQ} />
          <div className="mt-4">
            <Loaded query={products}>
              {(rows) => (
                <>
                  <Table headers={['SKU', 'Nome', 'Tipo', 'Stato', 'Sito']}>
                    {rows.map((p) => (
                      <tr key={p.id}>
                        <td className="font-mono text-xs">{p.sku}</td>
                        <td><Link className="text-cyan hover:underline" to={`/catalog/${p.id}`}>{p.name}</Link></td>
                        <td>{labels[p.product_type]}</td>
                        <td>
                          <Badge tone={p.status === 'active' ? 'success' : 'neutral'}>{labels[p.status]}</Badge>
                          {!p.available && <Badge tone="danger">Non disponibile</Badge>}
                        </td>
                        <td>{p.website_visible ? 'Visibile' : '—'}</td>
                      </tr>
                    ))}
                  </Table>
                  {rows.length === 0 && <p className="mt-3 text-sm text-muted">Nessun prodotto.</p>}
                </>
              )}
            </Loaded>
          </div>
        </Card>
        {writable && (
          <>
            <Card title="Nuovo prodotto">
              <ProductForm
                initial={emptyProduct}
                categories={categories.data ?? []}
                submitLabel="Crea prodotto"
                pending={send.isPending}
                error={send.error}
                onSubmit={(body) =>
                  send.mutate({ method: 'POST', path: '/products', body }, { onSuccess: ({ id }) => navigate(`/catalog/${id}`) })
                }
              />
            </Card>
            <Card title="Categorie">
              <p className="mb-3 text-sm text-muted">{categories.data?.map((c) => c.name).join(', ') || 'Nessuna categoria.'}</p>
              <CategoryForm value={category} onChange={setCategory} />
              {categories.error && <Alert>{describe(categories.error)}</Alert>}
            </Card>
          </>
        )}
      </div>
    </>
  );
}

function CategoryForm({ value, onChange }: { value: string; onChange: (v: string) => void }) {
  const send = useSend();
  return (
    <form
      className="flex items-end gap-3"
      onSubmit={(e) => {
        e.preventDefault();
        send.mutate({ method: 'POST', path: '/categories', body: { name: value, parent_id: null } }, { onSuccess: () => onChange('') });
      }}
    >
      <TextInput label="Nuova categoria" required maxLength={100} value={value} onChange={onChange} />
      <Button type="submit" variant="secondary" disabled={send.isPending}>Aggiungi</Button>
      {send.error && <Alert>{describe(send.error)}</Alert>}
    </form>
  );
}
