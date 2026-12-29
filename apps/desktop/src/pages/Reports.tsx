import { useState } from 'react';
import { describe, useApp } from '../api/client';
import { type CustomerSummary, type Product, money, percent } from '../api/commerce';
import { useGet } from '../api/hooks';
import { Alert, Button, Card, PageHeader, Table } from '../ds';
import { Loaded, SelectInput, TextInput } from '../ds/forms';
import { MonthlyChart } from './MonthlyChart';

export interface Metrics {
  to: string;
  currencies: {
    currency: string;
    start_mrr: string;
    new_mrr: string;
    expansion_mrr: string;
    contraction_mrr: string;
    churned_mrr: string;
    at_risk_mrr: string;
    mrr: string;
    arr: string;
    active: number;
    active_start: number;
    churned: number;
    churn_rate: string | null;
  }[];
  trend: { month: string; currency: string; total: string }[];
}
interface Available {
  id: string;
  title: string;
  filters: string[];
}
interface ReportTable {
  columns: { label: string; kind: 'text' | 'date' | 'number' | 'money' }[];
  rows: string[][];
  totals: { label: string; currency: string; value: string }[];
}

const SHOWN = 200;
const empty = { from: '', to: '', product_id: '', customer_id: '', sale_type: '' };
type Filters = typeof empty;

function query(filters: Filters, supported: string[]) {
  const names: Record<keyof Filters, string> = {
    from: 'period', to: 'period', product_id: 'product', customer_id: 'customer', sale_type: 'sale_type',
  };
  return new URLSearchParams(
    (Object.keys(filters) as (keyof Filters)[])
      .filter((key) => filters[key] && supported.includes(names[key]))
      .map((key) => [key, filters[key]]),
  ).toString();
}

export function cell(value: string, kind: ReportTable['columns'][number]['kind'], currency: string) {
  if (kind === 'money') return money(value, currency);
  if (kind === 'date' && value) return value.split('-').reverse().join('/');
  return value;
}

export function Reports() {
  const { can } = useApp();
  const reports = useGet<Available[]>('/reports');
  const customers = useGet<CustomerSummary[]>('/customers', can('customers.read'));
  const products = useGet<Product[]>('/products', can('catalog.read'));
  const [filters, setFilters] = useState(empty);
  const [selected, setSelected] = useState('');
  const set = (key: keyof Filters) => (value: string) => setFilters((f) => ({ ...f, [key]: value }));
  const report = reports.data?.find((r) => r.id === selected) ?? reports.data?.[0];
  const badPeriod = Boolean(filters.from && filters.to && filters.from > filters.to);

  return (
    <>
      <PageHeader title="Report" description="Dati gestionali, non fiscali. Il periodo predefinito va dal 1° gennaio a oggi." />
      <div className="max-w-6xl space-y-4">
        <Card title="Filtri">
          <div className="grid items-end gap-4 sm:grid-cols-3 xl:grid-cols-5">
            <TextInput label="Dal" type="date" value={filters.from} onChange={set('from')} />
            <TextInput label="Al" type="date" value={filters.to} onChange={set('to')} />
            {can('catalog.read') && (
              <SelectInput label="Prodotto" value={filters.product_id} onChange={set('product_id')} options={[['', 'Tutti'], ...(products.data ?? []).map((p): [string, string] => [p.id, p.name])]} />
            )}
            {can('customers.read') && (
              <SelectInput label="Cliente" value={filters.customer_id} onChange={set('customer_id')} options={[['', 'Tutti'], ...(customers.data ?? []).map((c): [string, string] => [c.id, c.name])]} />
            )}
            <SelectInput label="Tipo di vendita" value={filters.sale_type} onChange={set('sale_type')} options={[['', 'Tutti'], ['one_time', 'Una tantum'], ['new_subscription', 'Nuovo abbonamento'], ['renewal', 'Rinnovo']]} />
          </div>
          {badPeriod && <Alert>La data iniziale è successiva a quella finale.</Alert>}
        </Card>
        {!badPeriod && <RecurringRevenue filters={filters} />}
        <Loaded query={reports}>
          {() =>
            report && (
              <Card title="Report tabellare">
                <div className="mb-4 max-w-sm">
                  <SelectInput label="Report" value={report.id} onChange={setSelected} options={(reports.data ?? []).map((r) => [r.id, r.title])} />
                </div>
                {!badPeriod && <Result key={report.id} report={report} filters={filters} />}
              </Card>
            )
          }
        </Loaded>
      </div>
    </>
  );
}

function RecurringRevenue({ filters }: { filters: Filters }) {
  const metrics = useGet<Metrics>(`/reports/metrics?${query(filters, ['period', 'product', 'customer'])}`);
  return (
    <Card title="Ricavi ricorrenti (IVA esclusa)">
      <Loaded query={metrics}>
        {(data) =>
          data.currencies.length === 0 ? (
            <p className="text-sm text-muted">Nessun abbonamento pagato nel periodo.</p>
          ) : (
            <div className="space-y-6">
              {data.currencies.map((c) => {
                const amount = (value: string) => money(value, c.currency);
                const facts: [string, string][] = [
                  ['MRR', amount(c.mrr)],
                  ['ARR', amount(c.arr)],
                  ['Abbonamenti paganti', String(c.active)],
                  ['Churn abbonamenti', c.churn_rate === null ? 'non calcolabile' : `${percent(c.churn_rate)}%`],
                  ['MRR a inizio periodo', amount(c.start_mrr)],
                  ['Nuovo MRR', amount(c.new_mrr)],
                  ['Espansione', amount(c.expansion_mrr)],
                  ['Contrazione', amount(c.contraction_mrr)],
                  ['MRR perso', amount(c.churned_mrr)],
                  ['MRR a rischio (da pagare)', amount(c.at_risk_mrr)],
                ];
                return (
                  <section key={c.currency} aria-label={`Ricavi ricorrenti ${c.currency}`}>
                    <dl className="mb-4 grid gap-3 sm:grid-cols-3 xl:grid-cols-5">
                      {facts.map(([label, value]) => (
                        <div key={label}>
                          <dt className="text-xs text-muted">{label}</dt>
                          <dd className="text-lg font-semibold">{value}</dd>
                        </div>
                      ))}
                    </dl>
                    <MonthlyChart label="MRR" currency={c.currency} end={data.to} trend={data.trend.filter((t) => t.currency === c.currency)} />
                  </section>
                );
              })}
              <p className="text-xs text-muted">
                Churn: abbonamenti paganti a inizio periodo cancellati o scaduti entro la fine, in percentuale. Le prove gratuite non contano.
              </p>
            </div>
          )
        }
      </Loaded>
    </Card>
  );
}

function Result({ report, filters }: { report: Available; filters: Filters }) {
  const { api, session } = useApp();
  const params = query(filters, report.filters);
  const table = useGet<ReportTable>(`/reports/${report.id}?${params}`);
  const [outcome, setOutcome] = useState<{ ok: boolean; text: string } | null>(null);
  const [busy, setBusy] = useState(false);
  const ignored = (Object.keys(empty) as (keyof Filters)[]).some((k) => filters[k] && !query({ ...empty, [k]: filters[k] }, report.filters));

  async function download(format: 'csv' | 'pdf') {
    setBusy(true);
    setOutcome(null);
    try {
      const file = await api<{ file_name: string; content_type: string; data_base64: string }>(
        'GET',
        `/reports/${report.id}?${params}${params && '&'}format=${format}`,
      );
      setOutcome({ ok: true, text: await session.saveFile(file.file_name, file.content_type, file.data_base64) });
    } catch (error) {
      setOutcome({ ok: false, text: describe(error) });
    } finally {
      setBusy(false);
    }
  }

  return (
    <>
      <div className="mb-3 flex flex-wrap items-center gap-3">
        <Button variant="secondary" disabled={busy} onClick={() => download('csv')}>Esporta CSV</Button>
        <Button variant="secondary" disabled={busy} onClick={() => download('pdf')}>Esporta PDF</Button>
        {ignored && <span className="text-sm text-muted">Questo report non usa tutti i filtri scelti.</span>}
      </div>
      {outcome && (
        <div className="mb-3"><Alert tone={outcome.ok ? 'success' : undefined}>{outcome.text}</Alert></div>
      )}
      <Loaded query={table}>
        {(data) => {
          const currencyAt = data.columns.findIndex((c) => c.label === 'Valuta');
          return data.rows.length === 0 ? (
            <p className="text-sm text-muted">Nessun dato per i filtri scelti.</p>
          ) : (
            <>
              <div className="overflow-x-auto">
                <Table headers={data.columns.map((c) => c.label)}>
                  {data.rows.slice(0, SHOWN).map((row, i) => (
                    <tr key={i}>
                      {row.map((value, j) => (
                        <td key={j} className={`whitespace-nowrap ${data.columns[j].kind === 'money' ? 'text-right tabular-nums' : ''}`}>
                          {cell(value, data.columns[j].kind, row[currencyAt])}
                        </td>
                      ))}
                    </tr>
                  ))}
                </Table>
              </div>
              {data.rows.length > SHOWN && <p className="mt-2 text-sm text-muted">Prime {SHOWN} righe di {data.rows.length}. L’esportazione le contiene tutte.</p>}
              <ul className="mt-3 flex flex-wrap gap-x-6 gap-y-1 text-sm">
                {data.totals.map((t) => (
                  <li key={t.label + t.currency}>{t.label} (somma): <span className="font-semibold tabular-nums">{money(t.value, t.currency)}</span></li>
                ))}
              </ul>
            </>
          );
        }}
      </Loaded>
    </>
  );
}
