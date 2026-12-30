import { Search } from 'lucide-react';
import type { ReactNode } from 'react';
import { describe } from '../api/client';
import { Alert, Button, Field, inputClass } from '.';

export function TextInput({
  label,
  value,
  onChange,
  hint,
  ...props
}: Omit<React.InputHTMLAttributes<HTMLInputElement>, 'onChange' | 'value'> & {
  label: string;
  value: string;
  hint?: string;
  onChange: (value: string) => void;
}) {
  return (
    <Field label={label} hint={hint}>
      {(id) => (
        <input id={id} {...props} value={value} className={inputClass} onChange={(e) => onChange(e.target.value)} />
      )}
    </Field>
  );
}

export function SearchInput({ label, value, onChange }: { label: string; value: string; onChange: (value: string) => void }) {
  return (
    <div className="max-w-md">
      <Field label={label}>
        {(id) => (
          <div className="relative">
            <Search size={16} aria-hidden className="pointer-events-none absolute top-1/2 left-3 -translate-y-1/2 text-muted" />
            <input id={id} type="search" value={value} className={`${inputClass} pl-9`} onChange={(e) => onChange(e.target.value)} />
          </div>
        )}
      </Field>
    </div>
  );
}

export function SelectInput({
  label,
  value,
  onChange,
  options,
  disabled,
  required,
}: {
  label: string;
  value: string;
  onChange: (value: string) => void;
  options: [value: string, label: string][];
  disabled?: boolean;
  required?: boolean;
}) {
  return (
    <Field label={label}>
      {(id) => (
        <select id={id} value={value} disabled={disabled} required={required} className={inputClass} onChange={(e) => onChange(e.target.value)}>
          {options.map(([key, text]) => (
            <option key={key} value={key}>{text}</option>
          ))}
        </select>
      )}
    </Field>
  );
}

/** A list read in pages: what has arrived so far, and a button for the rest. */
export function Paged<T>({
  query,
  children,
}: {
  query: { data: T[] | undefined; error: unknown; hasNextPage: boolean; isFetchingNextPage: boolean; fetchNextPage: () => unknown };
  children: (rows: T[]) => ReactNode;
}) {
  return (
    <>
      <Loaded query={query}>{children}</Loaded>
      {query.hasNextPage && (
        <Button variant="secondary" className="mt-4" disabled={query.isFetchingNextPage} onClick={() => query.fetchNextPage()}>
          Carica altri
        </Button>
      )}
    </>
  );
}

/** Loading and error states of a query, then its content. */
export function Loaded<T>({
  query,
  children,
}: {
  query: { data: T | undefined; error: unknown };
  children: (data: T) => ReactNode;
}) {
  if (query.error) return <Alert>{describe(query.error)}</Alert>;
  if (query.data === undefined) {
    return (
      <div role="status" className="animate-pulse space-y-2">
        <span className="sr-only">Caricamento…</span>
        {[1, 2, 3].map((n) => (
          <div key={n} className="h-9 rounded-md bg-raised" />
        ))}
      </div>
    );
  }
  return <>{children(query.data)}</>;
}
