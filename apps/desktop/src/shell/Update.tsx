import { useMutation, useQuery } from '@tanstack/react-query';
import { describe, useApp } from '../api/client';
import { Alert, Button } from '../ds';

function useUpdate() {
  const { session } = useApp();
  const available = useQuery({
    queryKey: ['update'],
    queryFn: () => session.desktop!.updateAvailable(),
    enabled: session.desktop !== undefined,
    refetchInterval: 60 * 60 * 1000,
    retry: false,
  });
  const install = useMutation({ mutationFn: () => session.desktop!.installUpdate() });
  return { session, available, install };
}

/** In the top bar, only when there is something to install. */
export function UpdateButton() {
  const { available, install } = useUpdate();
  if (!available.data) return null;
  return (
    <Button variant="secondary" disabled={install.isPending} onClick={() => install.mutate()}>
      {install.isPending ? 'Aggiornamento in corso…' : `Aggiorna a ${available.data}`}
    </Button>
  );
}

export function UpdateStatus() {
  const { session, available, install } = useUpdate();
  if (!session.desktop) return null;
  const error = install.error ?? available.error;
  return (
    <div className="mt-3 space-y-3 text-sm">
      {error ? <Alert>{describe(error)}</Alert> : null}
      {!error && (
        <p className="text-muted">
          {available.isFetching ? 'Ricerca di aggiornamenti…' : available.data ? `È disponibile la versione ${available.data}.` : 'L’applicazione è aggiornata.'}
        </p>
      )}
      <div className="flex gap-2">
        {available.data && (
          <Button disabled={install.isPending} onClick={() => install.mutate()}>
            {install.isPending ? 'Aggiornamento in corso…' : 'Installa e riavvia'}
          </Button>
        )}
        <Button variant="secondary" disabled={available.isFetching} onClick={() => available.refetch()}>
          Cerca aggiornamenti
        </Button>
      </div>
    </div>
  );
}
