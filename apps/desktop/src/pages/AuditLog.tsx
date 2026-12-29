import { useInfiniteQuery } from '@tanstack/react-query';
import { type AuditEntry, describe, useApp } from '../api/client';
import { Alert, Button, Card, Table } from '../ds';

const PAGE = 50;

export function AuditLog() {
  const { api } = useApp();
  const log = useInfiniteQuery({
    queryKey: ['audit'],
    initialPageParam: null as number | null,
    queryFn: ({ pageParam }) =>
      api<AuditEntry[]>('GET', `/audit-logs?limit=${PAGE}${pageParam ? `&before=${pageParam}` : ''}`),
    getNextPageParam: (last) => (last.length === PAGE ? last[last.length - 1].id : null),
    staleTime: 0,
  });
  const entries = log.data?.pages.flat() ?? [];

  return (
    <Card title="Operazioni registrate">
      {log.error && <Alert>{describe(log.error)}</Alert>}
      <Table headers={['Data', 'Autore', 'Operazione', 'Dettaglio']}>
        {entries.map((entry) => (
          <tr key={entry.id}>
            <td className="whitespace-nowrap">{new Date(entry.occurred_at).toLocaleString('it-IT')}</td>
            <td>{entry.actor_name ?? 'Sistema'}</td>
            <td><code className="text-cyan">{entry.action}</code></td>
            <td>
              <details>
                <summary className="cursor-pointer text-muted">{entry.entity_type}</summary>
                <pre className="mt-2 max-w-md overflow-auto text-xs">
                  {JSON.stringify({ prima: entry.before_data, dopo: entry.after_data }, null, 2)}
                </pre>
              </details>
            </td>
          </tr>
        ))}
      </Table>
      {!log.isPending && entries.length === 0 && <p className="mt-3 text-sm text-muted">Nessuna operazione.</p>}
      {log.hasNextPage && (
        <Button variant="secondary" className="mt-4" onClick={() => log.fetchNextPage()}>
          Carica precedenti
        </Button>
      )}
    </Card>
  );
}
