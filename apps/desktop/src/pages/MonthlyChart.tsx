import { money } from '../api/commerce';
import { Table } from '../ds';

/** The last 12 calendar months in Europe/Rome, as `YYYY-MM`. */
export function lastMonths(now = new Date()) {
  const today = new Intl.DateTimeFormat('en-CA', { timeZone: 'Europe/Rome', year: 'numeric', month: '2-digit' })
    .format(now);
  const [year, month] = today.split('-').map(Number);
  return Array.from({ length: 12 }, (_, i) =>
    new Date(Date.UTC(year, month - 12 + i, 1)).toISOString().slice(0, 7),
  );
}

/** One series per chart, so no legend; hover or focus shows the value, the table lists all. */
export function MonthlyChart({
  label,
  currency,
  trend,
  end,
}: {
  label: string;
  currency: string;
  trend: { month: string; total: string }[];
  /** Last day of the period; today when absent. */
  end?: string;
}) {
  const totals = new Map(trend.map((t) => [t.month, t.total]));
  const months = lastMonths(end ? new Date(`${end}T12:00:00Z`) : undefined).map((month) => ({ month, total: totals.get(month) ?? '0' }));
  const max = Math.max(...months.map((m) => Number(m.total)), 1);
  const name = (month: string) =>
    new Date(`${month}-15`).toLocaleDateString('it-IT', { month: 'short', year: '2-digit' });

  return (
    <>
      <p className="mb-2 text-xs text-muted tabular-nums">Scala: 0 – {money(String(max), currency)}</p>
      <div className="flex h-44 items-end gap-0.5 border-b border-line">
        {months.map(({ month, total }) => (
          <div key={month} tabIndex={0} aria-label={`${name(month)}: ${money(total, currency)}`} className="group relative flex h-full flex-1 items-end justify-center">
            <div className="w-full max-w-9 rounded-t bg-accent group-hover:bg-cyan group-focus:bg-cyan" style={{ height: `${(Number(total) / max) * 100}%` }} />
            <span className="pointer-events-none absolute -top-6 z-10 hidden rounded border border-line bg-raised px-2 py-1 text-xs whitespace-nowrap group-hover:block group-focus:block">
              {name(month)}: {money(total, currency)}
            </span>
          </div>
        ))}
      </div>
      <div className="mt-1 flex gap-0.5 text-center text-[10px] text-muted">
        {months.map(({ month }) => (
          <span key={month} className="flex-1">{name(month)}</span>
        ))}
      </div>
      <details className="mt-3 text-sm">
        <summary className="cursor-pointer text-muted">Dati in tabella</summary>
        <Table headers={['Mese', label]}>
          {months.map(({ month, total }) => (
            <tr key={month}>
              <td>{name(month)}</td>
              <td className="tabular-nums">{money(total, currency)}</td>
            </tr>
          ))}
        </Table>
      </details>
    </>
  );
}
