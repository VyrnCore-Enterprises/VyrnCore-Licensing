# Database

PostgreSQL, schema `commerce`. Migrazioni in `database/migrations` (SQLx, solo in avanti).

## Convenzioni
- Chiavi `uuid`; importi `numeric(19,4)` con `currency char(3)`; aliquote `numeric(7,4)`.
- `timestamptz` ovunque; `version integer` per il controllo di concorrenza ottimistico.
- Stati come `text` con `CHECK`; transizioni controllate dal backend.
- Niente cancellazione di dati commerciali: `archived_at` o stato. Lo storico è in
  tabelle append-only.

## Ruoli database
- `commerce_owner`: possiede lo schema, esegue le migrazioni.
- `commerce_app`: usato dal server, privilegi minimi; su `audit_logs` solo `SELECT`/`INSERT`.

## Fase 1 (implementato)
`users`, `external_identity_references`, `roles`, `permissions`, `role_permissions`,
`user_roles`, `audit_logs`, `commercial_settings` (riga unica).

## Fase 2 (implementato)
`product_categories`, `products`, `product_bundle_items`, `product_assets`, `customers`,
`customer_addresses`, `pricing_plans`, `product_prices`, `discounts`, `coupons`, `orders`,
`order_items`, `order_status_history`, `idempotency_keys`.

Protezioni nel database: il ruolo dell'applicazione non può cancellare ordini né
riscrivere importi (può solo cambiare lo stato di un ordine e chiudere un prezzo);
un solo prezzo in vigore per piano e valuta; `total = subtotal - discount_total + tax_total`.

## Fase 3 (implementato)
`payments`, `refunds`, `webhook_events`, `subscriptions`, `subscription_events`, `licenses`,
`license_activations`, `license_events`, `entitlements`, `entitlement_assignments`,
`contracts`, `contract_revisions`, `contract_assets`; viste `license_state` ed
`entitlement_state`. Un abbonamento ha un solo articolo (niente `subscription_items`).
Il ruolo dell'applicazione non può cancellare nulla né riscrivere importi.

Le migrazioni di ogni fase vengono aggiunte insieme al codice e ai test che le usano.

## Backup e ripristino
Vedi `DEPLOYMENT.md`.

## Fase 4
`subscription_periods`: periodi pagati di ogni abbonamento (solo inserimento; si può
accorciare `ends_at` alla cessazione). Vedi ADR 0006.

## Fase 5
`checkout_sessions`, `webhook_endpoints` (segreto cifrato), `webhook_deliveries` (coda
riempita da trigger), `customers.identity_issuer/subject`, `orders.web_key/web_hash`.
`checkout_sessions.expires_at = infinity`: pagamento differito in elaborazione.
