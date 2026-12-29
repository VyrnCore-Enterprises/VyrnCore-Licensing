# Sicurezza

## In vigore (Fase 1)
- **Autenticazione:** token OIDC verificati (firma RS256/ES256/EdDSA, issuer, audience,
  scadenza). L'audience dell'API deve differire dal client ID. Nessuna password in Commerce.
- **MFA:** richiesto `amr` contenente `mfa`; obbligatorio in staging e production.
  Il provider scelto deve emettere questo claim.
- **Autorizzazione:** RBAC letto dal database a ogni richiesta; un utente disabilitato
  perde subito l'accesso.
- **Anti-escalation:** nessuno modifica i propri ruoli; `users.manage` è solo del Super
  Administrator; resta sempre almeno un Super Administrator, anche in concorrenza.
- **Audit:** stessa transazione della modifica; trigger che vietano UPDATE, DELETE e
  TRUNCATE; il ruolo dell'applicazione ha solo SELECT e INSERT.
- **Database:** query parametriche; ruolo runtime senza DDL; `sslmode=verify-full`
  obbligatorio fuori da development.
- **HTTP:** rate limit per IP, limite del corpo, timeout, `no-store`, CORS vuoto di default.
- **Desktop:** token solo nel processo Rust e solo in memoria; CSP restrittiva; la webview
  raggiunge solo `/admin/v1/` del server configurato; redirect HTTP disabilitati.
- **Segreti:** `.env` ignorato da git; in produzione usare un secret manager.

## Fase 2
- **Prezzi e importi:** calcolati dal server; modificarli richiede `pricing.write`.
- **Codice fiscale:** AES-256-GCM, legato alla riga. La chiave `DATA_ENCRYPTION_KEY` va
  in un secret manager e in un backup separato: persa la chiave, il dato è perso. Si cambia
  con `commerce-api rotate-data-key` (vedi `DEPLOYMENT.md`).
- **GDPR:** l'audit dei clienti registra i campi modificati, non i valori; l'anonimizzazione
  cancella i dati personali. Gli ordini conservano intestazione e P.IVA; restano anche le
  note libere scritte sugli ordini, da non usare per dati personali.
- **Allegati:** tipo verificato dalla firma del file, nome su disco generato dal server,
  checksum verificato in lettura. Nessuna scansione antivirus.

## Fase 3
- **Attivazione:** solo a ordine interamente incassato (o totale zero, o prova gratuita).
- **Chiavi di licenza:** 125 bit casuali, mostrate una volta, salvate solo come SHA-256.
- **`/licensing/v1`** è raggiungibile senza utente: la chiave è la credenziale. Valgono il
  limite di richieste per IP e il limite di 4 KiB; in produzione limitare anche sul proxy.
- **Revoca della licenza:** blocca subito la licenza, ma i diritti (entitlement) dello
  stesso ordine si revocano a parte. Il rimborso totale revoca entrambi.
- **Dati di carte:** mai raccolti né salvati.
- **Note libere** (motivi di rimborso, condizioni contrattuali): l'anonimizzazione non le
  cancella; non scriverci dati personali non necessari.

## Fase 4
- Ogni report richiede i permessi dei dati che mostra, oltre a `reports.read`.
- Il riepilogo per il commercialista contiene il codice fiscale in chiaro quando manca la
  partita IVA; ogni esportazione è registrata nell'audit. I file salvati non sono cifrati.
- CSV: il testo libero non può diventare una formula.
- Il salvataggio desktop scrive solo in Download, mai eseguibili, mai sovrascrivendo.

## Fase 5
- **Superficie pubblica:** `/public/v1`, `/webhooks/v1`, `/licensing/v1`. `/admin/v1` ha una porta
  propria e il proxy la limita alla rete dello staff.
- **Isolamento:** il cliente deriva solo dal token; le risorse altrui rispondono 404.
- **Audience separati** per staff e clienti, controllati all'avvio.
- **Webhook in entrata:** firma, finestra di 5 minuti, importo e valuta, evento unico.
- **Chiavi Stripe** solo nell'ambiente del server; test fuori da production, live solo lì.
- **Registrazione:** l'email dichiarata non è verificata da Commerce; non usarla come prova
  d'identità per collegare account.
- **Abusi:** limite per IP soltanto; in produzione limitare checkout e registrazione sul proxy.

## Fase 6 — revisione interna
Corretto:
- API dello staff e API pubblica su porte separate (`PUBLIC_BIND`).
- Dietro il proxy il limite di richieste usa l'indirizzo del client, non quello del proxy.
- Webhook in uscita: il nome viene risolto e controllato all'invio e la connessione usa
  quegli indirizzi.
- Le chiamate al provider di pagamento non possono esaurire le connessioni al database.
- Arresto ordinato su SIGTERM.

Dipendenze (OSV, 2026-12-29): `npm audit` pulito; per Rust due avvisi: `crypto-bigint`
(temporizzazione; solo dal provider di sviluppo, accettato in `.cargo/audit.toml`) e
`chrono` dichiarato non mantenuto (da seguire). La CI esegue `cargo audit`.

Rischi aperti: nessuna revisione indipendente né penetration test; rotazione della chiave
di cifratura assente; audit senza copia esterna; allegati senza antivirus; limite di
richieste in memoria (non condiviso tra più istanze).

## Desktop 0.2.0
- L'indirizzo del server è configurabile: https, oppure http solo verso lo stesso computer;
  modificabile solo senza sessione, così un token non raggiunge un altro server.
- Le notifiche di Windows riportano numero d'ordine, cliente e importo: sono visibili a chi
  guarda lo schermo; si disattivano dal menu dell'icona.
- Certificato autoprodotto: vedi ADR 0008 prima di accettarlo come attendibile.

## Aggiornamenti
Le release sono pubbliche e non contengono segreti. L'app accetta solo pacchetti firmati con
la chiave di aggiornamento (ADR 0009): proteggere quella chiave e l'accesso al repository.

## Matrice ruoli
| Ruolo | Ambito |
|---|---|
| Super Administrator | tutto |
| Commerce Administrator | tutto tranne gestione utenti |
| Sales Manager | clienti, ordini, abbonamenti, contratti |
| Finance Manager | pagamenti, prezzi, impostazioni, audit |
| Product Manager | catalogo, prezzi, licenze |
| Read Only | lettura, esclusi utenti e audit |

La fonte esatta è `database/migrations/0001_foundation.sql`.

## Limiti noti
- TLS va terminato da un reverse proxy (vedi DEPLOYMENT.md).
- Nessun refresh token: alla scadenza si rifà il login.
- Sono cifrati solo i codici fiscali; il resto dipende dalla cifratura del database gestito.
- Chi possiede il database può rimuovere i trigger: per l'audit serve anche una copia
  esterna.
- Nessuna revisione di sicurezza indipendente è stata eseguita.

## GDPR
Degli utenti interni si conservano solo nome, email e identificativo del provider.
