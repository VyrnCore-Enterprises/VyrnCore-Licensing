import { type ReactNode, useRef, useState } from 'react';
import { Button } from '.';

/** For actions that cannot be undone: a second, explicit click. */
export function ConfirmButton({
  children,
  confirm,
  onConfirm,
  disabled,
}: {
  children: ReactNode;
  confirm: string;
  onConfirm: () => void;
  disabled?: boolean;
}) {
  const [asking, setAsking] = useState(false);
  if (!asking) {
    return <Button variant="danger" disabled={disabled} onClick={() => setAsking(true)}>{children}</Button>;
  }
  return (
    <span className="inline-flex flex-wrap items-center gap-2">
      <Button
        variant="danger"
        disabled={disabled}
        onClick={() => {
          setAsking(false);
          onConfirm();
        }}
      >
        {confirm}
      </Button>
      <Button variant="secondary" onClick={() => setAsking(false)}>Indietro</Button>
    </span>
  );
}

/**
 * An idempotency key that stays the same while the same content is retried.
 * `done` forgets it, so that a later identical operation is a new one.
 */
export function useAttemptKey() {
  const attempt = useRef({ content: '', key: '' });
  return {
    keyFor(value: unknown) {
      const content = JSON.stringify(value);
      if (attempt.current.content !== content) attempt.current = { content, key: crypto.randomUUID() };
      return attempt.current.key;
    },
    done() {
      attempt.current = { content: '', key: '' };
    },
  };
}
