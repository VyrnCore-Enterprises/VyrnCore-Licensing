import { keepPreviousData, useInfiniteQuery, useMutation, useQuery, useQueryClient } from '@tanstack/react-query';
import { useToast } from '../shell/Toasts';
import { describe, useApp } from './client';

export function useGet<T>(path: string, enabled = true) {
  const { api } = useApp();
  return useQuery({ queryKey: ['get', path], queryFn: () => api<T>('GET', path), enabled, staleTime: 0 });
}

const PAGE = 50;

/** A list read a page at a time, so that no record is out of reach. */
export function usePages<T>(path: string) {
  const { api } = useApp();
  const join = path.includes('?') ? '&' : '?';
  return useInfiniteQuery({
    queryKey: ['get', 'pages', path],
    initialPageParam: 0,
    queryFn: ({ pageParam }) => api<T[]>('GET', `${path}${join}limit=${PAGE}&offset=${pageParam}`),
    getNextPageParam: (last, all) => (last.length === PAGE ? all.length * PAGE : null),
    select: (data) => data.pages.flat(),
    placeholderData: keepPreviousData,
    staleTime: 0,
  });
}

export const MATCHES = 50;

/** The first records matching a search, for a field that picks one of them. */
export function useMatches<T>(path: string, q: string, enabled = true) {
  const { api } = useApp();
  const url = `${path}?limit=${MATCHES}&q=${encodeURIComponent(q)}`;
  return useQuery({
    queryKey: ['get', url],
    queryFn: () => api<T[]>('GET', url),
    enabled,
    placeholderData: keepPreviousData,
    staleTime: 0,
  });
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
