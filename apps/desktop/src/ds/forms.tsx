import type { ReactNode } from 'react';
import { describe } from '../api/client';
import { Alert, Field, inputClass } from '.';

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

/** Loading and error states of a query, then its content. */
export function Loaded<T>({
  query,
  children,
}: {
  query: { data: T | undefined; error: unknown };
  children: (data: T) => ReactNode;
}) {
  if (query.error) return <Alert>{describe(query.error)}</Alert>;
  if (query.data === undefined) return <p className="text-sm text-muted">Caricamento…</p>;
  return <>{children(query.data)}</>;
}
