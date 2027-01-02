import { Link } from 'react-router';
import { type ButtonHTMLAttributes, type ReactNode, useId } from 'react';
import { labels } from '../api/commerce';

export const inputClass =
  'w-full rounded-md border border-line bg-ink px-3 py-2 text-sm text-text transition-colors ' +
  'hover:border-muted/50 focus:border-accent disabled:opacity-60';

const variants = {
  primary: 'bg-accent-strong text-white hover:bg-accent',
  secondary: 'border border-line bg-raised text-text hover:border-muted/60',
  danger: 'border border-danger/40 text-danger hover:bg-danger/10',
};

export function Button({
  variant = 'primary',
  className = '',
  ...props
}: ButtonHTMLAttributes<HTMLButtonElement> & { variant?: keyof typeof variants }) {
  return (
    <button
      type="button"
      {...props}
      className={`inline-flex items-center justify-center gap-2 rounded-md px-3.5 py-2 text-sm font-semibold transition-colors disabled:cursor-not-allowed disabled:opacity-50 ${variants[variant]} ${className}`}
    />
  );
}

export function Card({ title, action, children }: { title?: string; action?: ReactNode; children: ReactNode }) {
  return (
    <section className="rounded-lg border border-line bg-surface">
      {title && (
        <header className="flex flex-wrap items-center justify-between gap-3 border-b border-line px-5 py-3">
          <h2 className="text-[15px] font-semibold">{title}</h2>
          {action}
        </header>
      )}
      <div className="p-5">{children}</div>
    </section>
  );
}

export function Field({
  label,
  hint,
  required,
  children,
}: {
  label: string;
  hint?: string;
  required?: boolean;
  children: (id: string) => ReactNode;
}) {
  const id = useId();
  return (
    <div className="space-y-1.5">
      <div className="flex gap-1 text-sm font-medium">
        <label htmlFor={id}>{label}</label>
        {/* Outside the label: the control itself already tells assistive technology. */}
        {required && <span aria-hidden title="Obbligatorio" className="text-danger">*</span>}
      </div>
      {children(id)}
      {hint && <p className="text-xs text-muted">{hint}</p>}
    </div>
  );
}

const tones = {
  neutral: 'border-line bg-raised text-muted',
  accent: 'border-cyan/30 bg-cyan/10 text-cyan',
  success: 'border-success/30 bg-success/10 text-success',
  danger: 'border-danger/30 bg-danger/10 text-danger',
  warn: 'border-warn/30 bg-warn/10 text-warn',
};

export function Badge({
  tone = 'neutral',
  children,
}: {
  tone?: keyof typeof tones;
  children: ReactNode;
}) {
  return (
    <span className={`inline-block rounded border px-1.5 py-0.5 text-xs font-medium whitespace-nowrap ${tones[tone]}`}>
      {children}
    </span>
  );
}

const orderTones: Record<string, keyof typeof tones> = { pending: 'warn', confirmed: 'accent', fulfilled: 'success', cancelled: 'danger' };

/** One colour for each order state, the same wherever an order appears. */
export function OrderBadge({ status }: { status: string }) {
  return <Badge tone={orderTones[status]}>{labels[status] ?? status}</Badge>;
}

export function Alert({ tone = 'danger', children }: { tone?: 'danger' | 'success'; children: ReactNode }) {
  return (
    <div role={tone === 'danger' ? 'alert' : 'status'} className={`rounded-lg border px-4 py-3 text-sm ${tones[tone]}`}>
      {children}
    </div>
  );
}

/** A form that stays out of the way until it is wanted. */
export function CreatePanel({ title, children }: { title: string; children: ReactNode }) {
  return (
    <details className="group rounded-lg border border-line bg-surface open:border-accent/50">
      <summary className="flex cursor-pointer list-none items-center gap-3 px-5 py-3 text-[15px] font-semibold select-none hover:bg-raised/60 [&::-webkit-details-marker]:hidden">
        <span aria-hidden className="grid size-6 place-items-center rounded-md bg-accent-strong text-lg leading-none text-white">
          <span className="transition-transform group-open:rotate-45">+</span>
        </span>
        {title}
      </summary>
      <div className="border-t border-line p-5">{children}</div>
    </details>
  );
}

export function Empty({ children }: { children: ReactNode }) {
  return <p className="rounded-md border border-dashed border-line px-4 py-8 text-center text-sm text-muted">{children}</p>;
}

export function PageHeader({ title, description, actions, back }: { title: string; description?: string; actions?: ReactNode; back?: { to: string; label: string } }) {
  return (
    <header className="mb-6 flex flex-wrap items-end justify-between gap-4">
      <div>
        {back && (
          <Link to={back.to} className="mb-1 inline-flex items-center gap-1 text-sm text-muted hover:text-text">
            <span aria-hidden>‹</span> {back.label}
          </Link>
        )}
        <h1 className="text-[28px] leading-tight font-semibold tracking-tight">{title}</h1>
        {description && <p className="mt-1 max-w-2xl text-sm text-muted">{description}</p>}
      </div>
      {actions}
    </header>
  );
}

export function Table({ headers, numeric = [], children }: {
  headers: string[];
  /** Headers of columns whose cells are right-aligned. */
  numeric?: string[];
  children: ReactNode;
}) {
  // An unnamed last column holds the row's actions: it stays in view when the table scrolls.
  const actions = headers.at(-1) === '' ? '[&_td:last-child]:sticky [&_td:last-child]:right-0 [&_td:last-child]:bg-surface' : '';
  return (
    <div className="overflow-x-auto">
      <table className={`w-full text-left text-sm [&_tbody_tr:hover]:bg-raised/60 [&_td]:border-t [&_td]:border-line [&_td]:px-2 [&_td]:py-2.5 lg:[&_td]:px-3 ${actions}`}>
        <thead className="text-[13px] text-muted">
          <tr>
            {headers.map((h) => (
              <th key={h} scope="col" className={`px-2 pb-2 font-medium lg:px-3 ${numeric.includes(h) ? 'text-right' : ''}`}>
                {h}
              </th>
            ))}
          </tr>
        </thead>
        <tbody>{children}</tbody>
      </table>
    </div>
  );
}
