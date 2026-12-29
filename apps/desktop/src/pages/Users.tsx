import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query';
import { type FormEvent, useState } from 'react';
import { type Role, type User, describe, useApp } from '../api/client';
import { Alert, Badge, Button, Card, Field, Table, inputClass, CreatePanel } from '../ds';

const emptyUser = { display_name: '', email: '', subject: '', role: 'read_only' };

export function UsersPanel() {
  const { api, can, me } = useApp();
  const client = useQueryClient();
  const users = useQuery({ queryKey: ['users'], queryFn: () => api<User[]>('GET', '/users') });
  const roles = useQuery({ queryKey: ['roles'], queryFn: () => api<Role[]>('GET', '/roles') });
  const [form, setForm] = useState(emptyUser);
  const manage = can('users.manage');

  const change = useMutation({
    mutationFn: ({ method, path, body }: { method: string; path: string; body: unknown }) =>
      api(method, path, body),
    onSettled: () => client.invalidateQueries({ queryKey: ['users'] }),
  });

  function create(event: FormEvent) {
    event.preventDefault();
    const { role, ...identity } = form;
    change.mutate(
      { method: 'POST', path: '/users', body: { ...identity, roles: [role] } },
      { onSuccess: () => setForm(emptyUser) },
    );
  }

  const input = (key: keyof typeof emptyUser) => ({
    value: form[key],
    required: true,
    className: inputClass,
    onChange: (e: { target: { value: string } }) => setForm({ ...form, [key]: e.target.value }),
  });
  const roleOptions = roles.data?.map((r) => (
    <option key={r.key} value={r.key}>{r.name}</option>
  ));
  const failure = users.error ?? roles.error ?? change.error;

  return (
    <div className="space-y-4">
      {failure && <Alert>{describe(failure)}</Alert>}
      <Card title="Utenti autorizzati">
        <Table headers={['Utente', 'Ruolo', 'Stato', '']}>
          {users.data?.map((user) => {
            const editable = manage && user.id !== me.id;
            return (
              <tr key={user.id}>
                <td>
                  <p className="font-medium">{user.display_name}</p>
                  <p className="text-xs text-muted">{user.email}</p>
                </td>
                <td>
                  <select
                    aria-label={`Ruolo di ${user.display_name}`}
                    className={inputClass}
                    disabled={!editable || change.isPending}
                    value={user.roles[0] ?? ''}
                    onChange={(e) =>
                      change.mutate({ method: 'PUT', path: `/users/${user.id}/roles`, body: { roles: [e.target.value] } })
                    }
                  >
                    {user.roles.length === 0 && <option value="">Nessun ruolo</option>}
                    {roleOptions}
                  </select>
                  {user.roles.length > 1 && (
                    <p className="mt-1 text-xs text-muted">Altri ruoli: {user.roles.slice(1).join(', ')}</p>
                  )}
                </td>
                <td>
                  <Badge tone={user.status === 'active' ? 'success' : 'danger'}>
                    {user.status === 'active' ? 'Attivo' : 'Disabilitato'}
                  </Badge>
                </td>
                <td className="text-right">
                  {editable && (
                    <Button
                      variant={user.status === 'active' ? 'danger' : 'secondary'}
                      disabled={change.isPending}
                      onClick={() =>
                        change.mutate({
                          method: 'PUT',
                          path: `/users/${user.id}/status`,
                          body: { status: user.status === 'active' ? 'disabled' : 'active' },
                        })
                      }
                    >
                      {user.status === 'active' ? 'Disabilita' : 'Riattiva'}
                    </Button>
                  )}
                </td>
              </tr>
            );
          })}
        </Table>
      </Card>
      {manage && (
        <CreatePanel title="Abilita un utente">
          <form onSubmit={create} className="grid gap-4 sm:grid-cols-2">
            <Field label="Nome">{(id) => <input id={id} maxLength={200} {...input('display_name')} />}</Field>
            <Field label="Email">{(id) => <input id={id} type="email" {...input('email')} />}</Field>
            <Field label="Identificativo Identity (subject)">{(id) => <input id={id} maxLength={255} {...input('subject')} />}</Field>
            <Field label="Ruolo">{(id) => <select id={id} {...input('role')}>{roleOptions}</select>}</Field>
            <div>
              <Button type="submit" disabled={change.isPending || !roles.data}>Abilita utente</Button>
            </div>
          </form>
        </CreatePanel>
      )}
    </div>
  );
}
