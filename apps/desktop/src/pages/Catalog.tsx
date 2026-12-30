import { useState } from 'react';
import { Link, useNavigate } from 'react-router';
import { describe, useApp } from '../api/client';
import { type Category, type Product, labels } from '../api/commerce';
import { useGet, usePages, useSend } from '../api/hooks';
import { Alert, Badge, Button, Card, PageHeader, Table, Empty, CreatePanel } from '../ds';
import { TextInput, SearchInput, Paged } from '../ds/forms';
import { ProductForm, emptyProduct } from './ProductForm';

export function Catalog() {
  const { can } = useApp();
  const [q, setQ] = useState('');
  const [category, setCategory] = useState('');
  const products = usePages<Product>(`/products?q=${encodeURIComponent(q)}`);
  const categories = useGet<Category[]>('/categories');
  const send = useSend<{ id: string }>();
  const navigate = useNavigate();
  const writable = can('catalog.write');

  return (
    <>
      <PageHeader title="Catalogo" description="Prodotti, servizi e bundle." />
      <div className="space-y-4">
        {writable && (
          <CreatePanel title="Nuovo prodotto">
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
          </CreatePanel>
        )}
        <Card title="Prodotti">
          <SearchInput label="Cerca per nome o SKU" value={q} onChange={setQ} />
          <div className="mt-4">
            <Paged query={products}>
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
                  {rows.length === 0 && <Empty>Nessun prodotto.</Empty>}
                </>
              )}
            </Paged>
          </div>
        </Card>
        {writable && (
            <Card title="Categorie">
              <p className="mb-3 text-sm text-muted">{categories.data?.map((c) => c.name).join(', ') || 'Nessuna categoria.'}</p>
              <CategoryForm value={category} onChange={setCategory} />
              {categories.error && <Alert>{describe(categories.error)}</Alert>}
            </Card>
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
