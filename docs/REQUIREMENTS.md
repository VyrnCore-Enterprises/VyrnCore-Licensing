# VyrnCore Commerce — Requisiti e analisi

## Prodotto
Centro di gestione commerciale dell'ecosistema VyrnCore. Fase 1–4: gestionale privato
(desktop Windows/macOS + API). Fase 5: API controllate per il sito web VyrnCore.
Il sito non accede mai al database.

## Requisiti funzionali (per modulo e fase)
| Modulo | Fase |
|---|---|
| Autenticazione (OIDC), utenti, ruoli, audit, impostazioni commerciali | 1 |
| Dashboard, prodotti, prezzi e piani, clienti, ordini | 2 |
| Licenze, abbonamenti, pagamenti, contratti, entitlement | 3 |
| Report, metriche (MRR, ARR, churn), CSV e PDF | 4 |
| API pubbliche, webhook, checkout, provider di pagamento | 5 |
| Hardening, performance, backup, deployment | 6 |

## Requisiti non funzionali
- Importi in decimale esatto (`numeric(19,4)` + codice valuta), mai floating point.
- Permessi verificati dal backend; il client serve solo a mostrare o nascondere.
- Audit log solo in aggiunta.
- Ambienti development, staging e production separati; nessun dato demo in production.
- Nessun segreto nel repository o nel frontend.
- GDPR: minimizzazione dei dati personali.

## Ruoli
Super Administrator, Commerce Administrator, Sales Manager, Finance Manager,
Product Manager, Read Only. Matrice permessi: `database/migrations`, vedi `SECURITY.md`.

## Criticità identificate
1. **Nome del repository.** Si chiama `VyrnCore-Licensing`, il prodotto è Commerce
   (il licensing è un suo modulo). Assunzione: questo è il repository di Commerce.
2. **VyrnCore Identity non esiste ancora.** Commerce è un *relying party* OIDC
   generico (ADR 0003). Prima di staging serve un provider reale con MFA.
3. **Hosting del backend non deciso.** Il desktop richiede un'API raggiungibile in
   HTTPS. Da decidere prima del primo ambiente condiviso.
4. **Firma dei binari.** macOS richiede build su macOS, account Apple Developer e
   notarizzazione; Windows un certificato di code signing. Sono costi ricorrenti.
5. **Fatturazione elettronica (SDI) non inclusa.** Commerce non è un sistema di
   fatturazione fiscalmente conforme: serve un provider dedicato.
6. **Provider di pagamento.** Stripe Checkout come primo adattatore (ADR 0007), da
   confermare e da provare con chiavi di test.
7. **Verifica licenze offline.** Deciso in Fase 3: sola verifica online (ADR 0005).
8. **Cancellazione GDPR e storico immutabile.** I dati personali vanno separati dalle
   registrazioni contabili, così da poterli pseudonimizzare (Fase 2).

## Assunzioni
- Lingua dell'interfaccia: italiano; codice, API e database in inglese.
- Valuta iniziale EUR; aliquota IVA predefinita 22%, modificabile.
- I prezzi di listino sono IVA esclusa; IVA calcolata e arrotondata per riga, a 2 decimali,
  con metà per eccesso. **Da confermare col commercialista** prima di emettere documenti.
- Valute gestite: EUR, USD, GBP, CHF (tutte a 2 decimali); mai sommate tra loro.
- "Vendite" in dashboard = ordini confermati o evasi, non incassi.
- Azienda singola (nessuna multi-tenancy): i "clienti" sono anagrafiche, non tenant.
