/** Shapes of the Phase 3 Admin API. Amounts are decimal strings, dates ISO strings. */
export interface Payment {
  id: string;
  order_id: string;
  order_number: string;
  billing_name: string;
  amount: string;
  refunded: string;
  currency: string;
  method: string;
  status: string;
  provider_reference: string;
  created_at: string;
}
export interface Subscription {
  id: string;
  customer_id: string;
  customer_name: string;
  product_id: string;
  product_name: string;
  plan_name: string;
  pending_plan_name: string | null;
  currency: string;
  quantity: number;
  unit_price: string;
  status: string;
  auto_renew: boolean;
  current_period_start: string;
  current_period_end: string;
}
export interface SubscriptionDetail extends Subscription {
  events: { event: string; actor_name: string | null; occurred_at: string }[];
  orders: { id: string; number: string; status: string; total: string; paid: string; created_at: string }[];
}
export interface License {
  id: string;
  customer_id: string;
  customer_name: string;
  product_name: string;
  key_hint: string;
  status: string;
  max_activations: number;
  active_activations: number;
  expires_at: string | null;
}
export interface LicenseDetail extends License {
  activations: { id: string; device_id: string; device_name: string; last_seen_at: string; deactivated_at: string | null }[];
  events: { event: string; occurred_at: string }[];
}
export interface Entitlement {
  id: string;
  customer_name: string;
  product_name: string;
  feature_key: string;
  limit_value: number | null;
  source: string;
  valid: boolean;
  valid_until: string | null;
}
export interface Feature {
  id: string;
  key: string;
  name: string;
  limit_value: number | null;
  active: boolean;
}
export interface Contract {
  id: string;
  number: string;
  customer_id: string;
  customer_name: string;
  product_id: string | null;
  title: string;
  terms: string;
  starts_on: string;
  ends_on: string | null;
  value: string | null;
  currency: string;
  status: string;
  expired: boolean;
  auto_renew: boolean;
  renewal_months: number;
  version: number;
}
export interface ContractDetail extends Contract {
  revisions: { revision: number; note: string; changed_by_name: string | null; changed_at: string }[];
  attachments: { id: string; file_name: string; size_bytes: number }[];
}

export const engineLabels: Record<string, string> = {
  trialing: 'In prova', active: 'Attivo', past_due: 'Scaduto, da pagare', suspended: 'Sospeso',
  cancelled: 'Cancellato', expired: 'Scaduto', revoked: 'Revocata', pending: 'In attesa',
  succeeded: 'Riuscito', failed: 'Fallito', draft: 'Bozza', terminated: 'Chiuso',
  order: 'Ordine', subscription: 'Abbonamento', manual: 'Manuale',
  activated: 'Attivazione', trial_started: 'Prova avviata', renewed: 'Rinnovo pagato', paid_after_end: 'Incasso dopo la chiusura, da rimborsare',
  renewal_on: 'Rinnovo automatico attivato', renewal_off: 'Rinnovo automatico disattivato',
  cancel_scheduled: 'Cancellazione a fine periodo', resumed: 'Riattivato',
  plan_change_scheduled: 'Cambio piano programmato', issued: 'Emessa', key_generated: 'Chiave generata',
  status_active: 'Riattivata', status_suspended: 'Sospesa', status_revoked: 'Revocata',
  deactivated: 'Disattivazione', released: 'Posto liberato', activation_refused_limit: 'Rifiutata: limite raggiunto',
  activation_refused_revoked: 'Rifiutata: revocata', activation_refused_suspended: 'Rifiutata: sospesa',
  activation_refused_expired: 'Rifiutata: scaduta',
};

export const date = (value: string | null) =>
  value ? new Date(value).toLocaleDateString('it-IT') : 'senza scadenza';
export const dateTime = (value: string) => new Date(value).toLocaleString('it-IT', { dateStyle: 'short', timeStyle: 'short' });
