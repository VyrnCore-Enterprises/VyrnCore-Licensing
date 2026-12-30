import { Search } from 'lucide-react';
import { type ReactNode, useState } from 'react';
import { describe } from '../api/client';
import { MATCHES, useMatches } from '../api/hooks';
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
    <Field label={label} hint={hint} required={props.required}>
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

/** Search and filters of a list, side by side while there is room. */
export function Toolbar({ children }: { children: ReactNode }) {
  return <div className="mb-4 grid items-end gap-3 sm:grid-cols-[minmax(0,28rem)_16rem]">{children}</div>;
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
    <Field label={label} required={required}>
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

/**
 * Picks one customer or product. The list holds the first matches only; when there may be
 * more, a search field appears above it, so that any record can be reached.
 */
export function RecordSelect<T extends { id: string; name: string }>({
  label,
  path,
  value,
  onChange,
  empty,
  accept,
  enabled,
  required,
}: {
  label: string;
  path: '/customers' | '/products';
  value: string;
  onChange: (value: string) => void;
  /** Text of the choice that selects nothing. */
  empty: string;
  accept?: (record: T) => boolean;
  enabled?: boolean;
  required?: boolean;
}) {
  const [q, setQ] = useState('');
  const [picked, setPicked] = useState<[string, string]>();
  const query = useMatches<T>(path, q, enabled);
  const found = query.data ?? [];
  const options = found.filter((r) => accept?.(r) ?? true).map((r): [string, string] => [r.id, r.name]);
  // The chosen record stays in the list while the search looks for something else.
  if (value && picked?.[0] === value && !options.some(([id]) => id === value)) options.unshift(picked);

  return (
    <div className="space-y-2">
      {(q !== '' || found.length === MATCHES) && (
        <Field label={`Cerca: ${label}`}>
          {(id) => (
            <input
              id={id}
              type="search"
              value={q}
              className={inputClass}
              onChange={(e) => setQ(e.target.value)}
              // Enter must not send the surrounding form.
              onKeyDown={(e) => e.key === 'Enter' && e.preventDefault()}
            />
          )}
        </Field>
      )}
      <SelectInput
        label={label}
        required={required}
        value={value}
        onChange={(next) => {
          setPicked(options.find(([id]) => id === next));
          onChange(next);
        }}
        options={[['', empty], ...options]}
      />
      {query.error && <Alert>{describe(query.error)}</Alert>}
    </div>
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
