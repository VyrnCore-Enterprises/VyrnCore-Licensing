# Roadmap tecnica

Una fase è completata solo quando i suoi criteri sono soddisfatti e i test passano.

## Fase 1 — Foundation (completata in locale)
- Repository, ambienti, migrazioni, ruoli database.
- API: validazione OIDC, RBAC, audit, utenti, impostazioni, health, OpenAPI.
- Desktop: design system, login, utenti, impostazioni, audit.
- **Accettazione:** test di autenticazione, autorizzazione, audit immutabile e
  concorrenza superati; build del desktop Windows.

## Fase 2 — Core Commerce (completata in locale)
Prodotti, prezzi con storico, sconti, clienti, ordini idempotenti, dashboard.
**Accettazione:** nessun ordine duplicato a parità di idempotency key (anche in
concorrenza); prezzi modificabili solo con permesso; totali verificati al centesimo.

## Fase 3 — Commercial Engine (completata in locale)
Licenze, abbonamenti, pagamenti (interfaccia provider), contratti, entitlement.
**Accettazione:** licenza revocata rifiutata; limite attivazioni rispettato in
concorrenza; nessuna attivazione senza pagamento confermato quando richiesto.

## Fase 4 — Analytics (completata in locale)
Report con filtri, MRR/ARR/churn, CSV e PDF, export per il commercialista.

## Fase 5 — Website Integration (completata in locale; Stripe non provato dal vivo)
Public API, webhook firmati, checkout, provider in sandbox.
**Accettazione:** isolamento tra clienti; webhook contraffatti o ripetuti rifiutati.

## Fase 6 — Hardening (preparata; firma, deployment e revisione esterna da eseguire)
Revisione di sicurezza, carico, backup con prova di ripristino, firma dei binari,
deployment, documentazione finale.
