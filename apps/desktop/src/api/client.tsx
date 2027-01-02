import { createContext, useContext } from 'react';
import type { Session } from './session';

export class ApiError extends Error {
  constructor(
    readonly status: number,
    readonly code: string,
    message: string,
  ) {
    super(message);
  }
}

export async function call<T>(
  session: Session,
  method: string,
  path: string,
  body?: unknown,
  idempotencyKey?: string,
): Promise<T> {
  const response = await session.request(method, `/admin/v1${path}`, body, idempotencyKey);
  if (response.status >= 400) {
    const problem = (response.body ?? {}) as { code?: string; message?: string };
    throw new ApiError(
      response.status,
      problem.code ?? 'error',
      problem.message ?? `Richiesta non riuscita (${response.status})`,
    );
  }
  return response.body as T;
}

const messages: Record<string, string> = {
  unauthorized: 'La sessione è scaduta. Accedi di nuovo.',
  mfa_required: 'Serve l’autenticazione a più fattori. Se hai appena configurato il codice, esci e accedi di nuovo.',
  permission_denied: 'Non hai il permesso per questa operazione.',
  self_modification: 'Non puoi modificare i tuoi ruoli o il tuo stato.',
  last_super_admin: 'Deve restare almeno un Super Administrator attivo.',
  stale_version: 'I dati sono stati modificati da un altro utente. Ricarica e riprova.',
  already_exists: 'Esiste già un elemento con questi dati (codice, SKU, nome o email).',
  invalid_transition: 'Cambio di stato non consentito.',
  overpayment: 'I pagamenti supererebbero il totale dell’ordine.',
  order_closed: 'L’ordine è annullato o rimborsato.',
  subscription_ended: 'L’abbonamento è concluso: rimborsa quanto già incassato per questo rinnovo.',
  bundle_contents: 'Il bundle ha contenuti (o il prodotto fa parte di un bundle): toglili prima di cambiare tipo.',
  has_payments: 'Prima di annullare l’ordine registra il rimborso dei pagamenti.',
  refund_not_allowed: 'Si può rimborsare solo quanto incassato.',
  trial_used: 'Il cliente ha già avuto una prova di questo prodotto.',
  license_revoked: 'La licenza è revocata.',
  active_subscriptions: 'Prima cancella gli abbonamenti del cliente.',
  anonymised: 'Questa anagrafica è anonimizzata e non si può più modificare.',
  rate_limited: 'Troppe richieste. Riprova tra un minuto.',
  identity_unavailable: 'Il servizio di identità non è raggiungibile.',
};

export function describe(error: unknown): string {
  if (error instanceof ApiError) {
    if (error.code === 'identity_not_provisioned') {
      return `Questo account non è abilitato in Commerce. Comunica a un amministratore: ${error.message}`;
    }
    return messages[error.code] ?? error.message;
  }
  return error instanceof Error ? error.message : String(error);
}

export interface Me {
  id: string;
  subject: string;
  display_name: string;
  email: string;
  roles: string[];
  permissions: string[];
}

export interface Settings {
  legal_name: string;
  vat_number: string;
  default_currency: string;
  default_vat_rate: string;
  version: number;
}

export interface Role {
  key: string;
  name: string;
}

export interface User {
  id: string;
  display_name: string;
  email: string;
  status: 'active' | 'disabled';
  roles: string[];
}

export interface AuditEntry {
  id: number;
  occurred_at: string;
  actor_name: string | null;
  action: string;
  entity_type: string;
  entity_id: string;
  before_data: unknown;
  after_data: unknown;
}

export const AppContext = createContext<{ session: Session; me: Me } | null>(null);

export function useApp() {
  const context = useContext(AppContext);
  if (!context) throw new Error('AppContext mancante');
  return {
    ...context,
    can: (permission: string) => context.me.permissions.includes(permission),
    api: <T,>(method: string, path: string, body?: unknown, idempotencyKey?: string) =>
      call<T>(context.session, method, path, body, idempotencyKey),
  };
}
