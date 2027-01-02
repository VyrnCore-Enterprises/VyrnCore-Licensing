# API

La specifica OpenAPI è generata dal codice: `GET /admin/v1/openapi.json` (autenticata).

## Admin API (Fase 1)
Autenticazione: `Authorization: Bearer <access token OIDC>`.

| Metodo e percorso | Permesso | Note |
|---|---|---|
| GET /health/live, /health/ready | nessuno | stato del processo e del database |
| GET /admin/v1/me | utente abilitato | profilo, ruoli, permessi |
| GET /admin/v1/roles | users.read | |
| GET /admin/v1/users | users.read | massimo 500 |
| POST /admin/v1/users | users.manage | abilita un `subject` |
| PUT /admin/v1/users/{id}/roles | users.manage | non su se stessi |
| PUT /admin/v1/users/{id}/status | users.manage | `active` o `disabled` |
| GET /admin/v1/settings | settings.read | |
| PUT /admin/v1/settings | settings.write | richiede la `version` letta |
| GET /admin/v1/audit-logs?before=&limit= | audit.read | dal più recente, max 200 |

## Elenchi a pagine
Prodotti, clienti, ordini, pagamenti, abbonamenti, licenze, entitlement e contratti
accettano `q` (testo da cercare), `limit` (1–500, predefinito 500) e `offset`.

## Fase 2
Tutti sotto `/admin/v1`. Gli importi sono stringhe decimali.

| Percorsi | Lettura | Scrittura |
|---|---|---|
| GET/POST /categories, /products; GET/PUT /products/{id}; PUT /products/{id}/bundle-items | catalog.read | catalog.write |
| POST /products/{id}/assets; GET /assets/{id}; PUT /assets/{id}/archive | catalog.read | catalog.write |
| GET/POST /plans; GET/POST /plans/{id}/prices; PUT /plans/{id}/active | pricing.read | pricing.write |
| GET/POST /discounts, /coupons; PUT …/{id}/active | pricing.read | pricing.write |
| GET/POST /customers; GET/PUT /customers/{id} | customers.read | customers.write |
| POST /customers/{id}/anonymise | | customers.write + settings.write |
| POST /orders/quote, /orders; PUT /orders/{id}/status; GET /orders, /orders/{id} | orders.read | orders.write |
| GET /dashboard | reports.read | |

- `POST /orders` richiede l'header `Idempotency-Key` (8–100 caratteri). Stessa chiave e
  stesso corpo restituiscono lo stesso ordine; corpo diverso: 422 `idempotency_key_reused`.
- Il prezzo concordato (`unit_price`) richiede anche `pricing.write`.
- Stati: `pending → confirmed → fulfilled`; `pending|confirmed → cancelled`
  (altrimenti 409 `invalid_transition`).
- Allegati: PNG, JPEG, WebP, PDF fino a 5 MiB, in base64; limite di 7 MiB solo su quella
  route. Gli elenchi sono limitati a 500 righe.

## Fase 3
| Percorsi (`/admin/v1`) | Lettura | Scrittura |
|---|---|---|
| /payments; PUT /payments/{id}/status; POST /payments/{id}/refunds | payments.read | payments.write |
| /subscriptions; …/{id}/cancel, auto-renew, suspend, resume, plan; …/run-billing | subscriptions.read | subscriptions.write |
| /licenses; …/{id}/key, status; PUT /activations/{id}/release | licenses.read | licenses.write |
| /entitlements; …/{id}/revoke; GET /entitlements/check | licenses.read | licenses.write |
| /features; PUT /features/{id}/active | catalog.read | catalog.write |
| /contracts; …/{id}/renew, assets; GET /contract-assets/{id} | contracts.read | contracts.write |

`POST /payments` e `POST …/refunds` richiedono `Idempotency-Key`. `POST /subscriptions`
avvia solo prove gratuite: gli abbonamenti a pagamento nascono da un ordine pagato.

### API licenze (`/licensing/v1`, per il software venduto)
`POST /activate`, `/verify`, `/deactivate` con `{ key, device_id, device_name? }`. La chiave
è la credenziale. Risposta valida: SKU, scadenza e funzionalità. Errori: `invalid_license`
(404), `license_revoked`, `license_suspended`, `license_expired`, `not_activated` (403),
`activation_limit_reached` (409). Il software deve chiedere al server: non esiste verifica
offline.

## Report (Fase 4)
| Percorso (`/admin/v1`) | Permessi |
|---|---|
| GET /reports (quelli disponibili all'utente) | reports.read |
| GET /reports/metrics?from&to&product_id&customer_id | reports.read |
| GET /reports/{id}?…&sale_type&format=json\|csv\|pdf | reports.read e quelli dei dati |

`id`: sales, customers (customers.read); revenue, accountant (anche payments.read);
subscriptions, renewals (anche subscriptions.read); products. `customer_id` richiede
customers.read. Date in Europe/Rome, estremi inclusi; predefinito dal 1° gennaio a oggi.
Un filtro non supportato dà 422. CSV e PDF arrivano come `{file_name, content_type,
data_base64}`. «Vendite» sono gli ordini confermati o evasi; «incassi» i pagamenti riusciti
alla data di accredito, con i rimborsi in negativo.

## Sito web (Fase 5)
`/public/v1`, token cliente (`aud` = `PUBLIC_OIDC_AUDIENCE`), tranne il catalogo.

| Percorso | Note |
|---|---|
| GET /products | pubblico; solo prodotti «visibili sul sito», prezzi IVA esclusa |
| GET, POST /me | profilo; POST registra un nuovo cliente `{kind,name,email,vat_number?,tax_code?}` |
| POST /checkout | `Idempotency-Key`; `{currency,payment_method: card\|bank_transfer,coupon_code?,items:[{plan_id,quantity}]}` → `{id,number,payment_url}` |
| POST /orders/{id}/pay | pagina di pagamento per il residuo (anche rinnovi) |
| GET /orders, /subscriptions, /licenses, /entitlements | solo del cliente del token |
| POST /subscriptions/{id}/cancel | a fine periodo |
| POST /licenses/{id}/key | nuova chiave, mostrata una volta |

`POST /webhooks/v1/stripe`: solo per il provider. Admin: `/integrations`,
`/webhook-endpoints`, `/webhook-deliveries` (settings.read/write),
`/customers/{id}/identity` (collegare richiede customers.write e settings.write).

## Errori
`{ "code": "...", "message": "..." }` — 401 `unauthorized`; 403 `permission_denied`,
`mfa_required`, `identity_not_provisioned`, `self_modification`; 404; 409
`already_exists`, `stale_version`, `last_super_admin`, `subscription_ended`,
`payment_processing`, `bundle_contents`; 422 `validation_failed`;
429 `rate_limited`. Limite corpo 64 KiB, timeout 15 s. Gli errori di formato rilevati
da Axum (JSON non valido) hanno corpo testuale.

## Modello delle API delle fasi successive (non implementate)
Admin: `/licenses`, `/subscriptions`, `/payments`, `/contracts`, `/entitlements`, `/reports`.

Public (`/public/v1`, listener separato): `GET /catalog`, `GET /plans`, `POST /orders`,
`GET /orders/{id}`, `POST /orders/{id}/checkout`, `POST /subscriptions/{id}/cancel`,
`POST /licenses/verify`, `POST /entitlements/check`,
`POST /webhooks/payments/{provider}` (firma verificata).
