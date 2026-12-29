import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query';
import { useToast } from '../shell/Toasts';
import { describe, useApp } from './client';

export function useGet<T>(path: string, enabled = true) {
  const { api } = useApp();
  return useQuery({ queryKey: ['get', path], queryFn: () => api<T>('GET', path), enabled, staleTime: 0 });
}

/** A write; afterwards every read is refreshed, because totals and lists overlap. */
export function useSend<T = unknown>() {
  const { api } = useApp();
  const client = useQueryClient();
  const toast = useToast();
  return useMutation({
    mutationFn: (request: { method: 'POST' | 'PUT'; path: string; body: unknown; key?: string }) =>
      api<T>(request.method, request.path, request.body, request.key),
    onSuccess: (_, request) => {
      // A quote only calculates.
      if (request.path !== '/orders/quote') toast(request.method === 'POST' ? 'Operazione completata' : 'Modifiche salvate');
    },
    onError: (error) => toast(describe(error), 'error'),
    onSettled: () => client.invalidateQueries({ queryKey: ['get'] }),
  });
}
