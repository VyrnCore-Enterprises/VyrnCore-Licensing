/** Shapes of the Phase 2 Admin API. Amounts are decimal strings, never numbers. */
export interface Product {
  id: string;
  sku: string;
  name: string;
  description: string;
  category_id: string | null;
  product_type: string;
  status: string;
  available: boolean;
  product_version: string;
  documentation_url: string;
  website_visible: boolean;
  vat_rate: string | null;
  version: number;
}
export interface Asset {
  id: string;
  file_name: string;
  content_type: string;
  size_bytes: number;
}
export interface ProductDetail extends Product {
  assets: Asset[];
  bundle_items: { product_id: string; quantity: number }[];
}
export interface Category {
  id: string;
  name: string;
}
export interface Plan {
  id: string;
  product_id: string;
  product_name: string;
  name: string;
  billing: 'one_time' | 'month' | 'year';
  interval_count: number;
  trial_days: number;
  customer_id: string | null;
  active: boolean;
  prices: { currency: string; amount: string }[];
}
export interface PriceRecord {
  currency: string;
  amount: string;
  valid_from: string;
  valid_to: string | null;
  created_by_name: string;
}
export interface Discount {
  id: string;
  name: string;
  kind: 'percent' | 'fixed';
  value: string;
  currency: string | null;
  active: boolean;
}
export interface Coupon {
  id: string;
  code: string;
  discount_name: string;
  max_redemptions: number | null;
  redemptions: number;
  active: boolean;
}
export interface CustomerSummary {
  id: string;
  kind: string;
  name: string;
  email: string;
  vat_number: string;
  status: string;
}
export interface Address {
  kind: string;
  line1: string;
  postal_code: string;
  city: string;
  province: string;
  country: string;
}
export interface Customer extends CustomerSummary {
  phone: string;
  tax_code: string;
  notes: string;
  external_ref: string;
  version: number;
  addresses: Address[];
}
export interface OrderSummary {
  id: string;
  number: string;
  customer_id: string;
  billing_name: string;
  currency: string;
  status: string;
  total: string;
  created_at: string;
}
export interface OrderLine {
  description: string;
  quantity: number;
  unit_price: string;
  discount: string;
  vat_rate: string;
  tax: string;
  total: string;
}
export interface Totals {
  subtotal: string;
  discount_total: string;
  tax_total: string;
  total: string;
  items: OrderLine[];
}
export interface Order extends OrderSummary, Totals {
  billing_vat: string;
  payment_method: string;
  paid: string;
  notes: string;
  history: { status: string; note: string; changed_by_name: string | null; changed_at: string }[];
}
export interface Dashboard {
  collected: { currency: string; all_time: string; this_month: string }[];
  active_subscriptions: number;
  trialing_subscriptions: number;
  expiring_subscriptions: number;
  past_due_subscriptions: number;
  payments_succeeded_this_month: number;
  payments_failed_this_month: number;
  sales: { currency: string; all_time: string; this_month: string }[];
  trend: { month: string; currency: string; total: string }[];
  pending_orders: number;
  new_customers_this_month: number;
  top_products: { name: string; quantity: number }[];
  recent_orders: OrderSummary[];
}

export const CURRENCIES = ['EUR', 'USD', 'GBP', 'CHF'];

export const labels: Record<string, string> = {
  software: 'Software', saas: 'SaaS', digital_license: 'Licenza digitale',
  it_service: 'Servizio IT', ai_service: 'Servizio AI', bundle: 'Bundle',
  draft: 'Bozza', active: 'Attivo', archived: 'Archiviato', anonymised: 'Anonimizzato',
  person: 'Persona', company: 'Azienda',
  pending: 'In attesa', confirmed: 'Confermato', fulfilled: 'Evaso', cancelled: 'Annullato',
  bank_transfer: 'Bonifico', card: 'Carta', cash: 'Contanti', other: 'Altro',
  billing: 'Fatturazione', shipping: 'Spedizione', registered: 'Sede legale',
};

/** Display only: calculations happen on the server with exact decimals. */
export const money = (amount: string, currency: string) =>
  // Italian rules would write 4488,00: the thousands separator is always wanted here.
  new Intl.NumberFormat('it-IT', { style: 'currency', currency, useGrouping: 'always' }).format(Number(amount));

export const percent = (value: string) => `${Number(value).toLocaleString('it-IT')}%`;

/** The server's fixed decimals ("22.0000") as a person would type them ("22"). */
export const trimZeros = (value: string) => value.replace(/\.0+$|(\.\d*?)0+$/, '$1');
export const decimalInput = (value: string) => value.trim().replace(',', '.');
export const DECIMAL_PATTERN = '\\d{1,9}([.,]\\d{1,4})?';

export function billingLabel(plan: Pick<Plan, 'billing' | 'interval_count'>) {
  if (plan.billing === 'one_time') return 'Una tantum';
  const n = plan.interval_count;
  if (plan.billing === 'month') return n === 1 ? 'Mensile' : `Ogni ${n} mesi`;
  return n === 1 ? 'Annuale' : `Ogni ${n} anni`;
}
