# Integrazioni

| Integrazione | Stato | Contratto previsto |
|---|---|---|
| VyrnCore Identity | da realizzare; Commerce accetta qualsiasi OIDC | vedi sotto |
| Sito web VyrnCore | API pronta, sito da realizzare | `/public/v1`, webhook firmati, idempotenza |
| Stripe Checkout | adattatore pronto, da provare con chiavi di test | nessun dato carta in Commerce |
| Fatturazione elettronica | non pianificata nel codice | provider fiscale esterno + export |
| VyrnCore CRM | futura | API clienti; Commerce non dipende dal CRM |
| Object storage | oggi cartella locale (`ASSET_DIR`); S3 non ancora realizzato | compatibile S3 |

## Requisiti per il provider OIDC
- Discovery e JWKS; firma RS256, ES256 o EdDSA.
- Client pubblico per il desktop: Authorization Code + PKCE, redirect
  `http://127.0.0.1:<porta variabile>/callback`.
- Access token JWT con `aud` uguale a `OIDC_AUDIENCE`, `sub` stabile, `amr` con `mfa`.

## Attivare Stripe in sandbox
1. Nel `.env` del server: `STRIPE_SECRET_KEY=sk_test_…`, `PUBLIC_SITE_URL`, `PUBLIC_OIDC_AUDIENCE`.
2. In Stripe creare un webhook verso `https://<api>/webhooks/v1/stripe` con gli eventi
   `checkout.session.completed`, `checkout.session.async_payment_succeeded`,
   `checkout.session.async_payment_failed`, `checkout.session.expired`; copiare il segreto in
   `STRIPE_WEBHOOK_SECRET`. In locale: `stripe listen --forward-to 127.0.0.1:8080/webhooks/v1/stripe`.
3. Riavviare il server e fare un acquisto con una carta di prova di Stripe.

Con un metodo differito (es. addebito SEPA) l'ordine resta «in elaborazione» finché Stripe non
conferma o rifiuta: nel frattempo `POST /public/v1/orders/{id}/pay` risponde
`409 payment_processing` e il sito deve mostrare l'attesa.

## Ricevere i webhook (sito)
Verificare `Commerce-Signature` (`t`, `v1` = HMAC-SHA256 di `t.corpo` col segreto del
destinatario), rifiutare `t` più vecchi di 5 minuti e gli `id` già elaborati, rispondere 2xx.
Eventi: `order.paid|cancelled`, `payment.failed|refunded`, `subscription.*`,
`license.issued|active|suspended|revoked`.
