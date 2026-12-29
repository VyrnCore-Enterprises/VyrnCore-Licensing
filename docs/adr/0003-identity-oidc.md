# ADR 0003 — Autenticazione OIDC, autorizzazione in Commerce
Stato: accettato, 2026-12-29.

**Contesto.** VyrnCore Identity non esiste ancora; non vogliamo un sistema parallelo.
**Decisione.** Commerce non conserva password. Accetta token firmati di un provider
OIDC configurato (issuer + audience). L'identità è la coppia `(issuer, subject)`.
Ruoli e permessi restano nel database di Commerce: un claim nel token non concede nulla.
MFA è applicata dal provider e verificata dall'API tramite il claim `amr`.
In sviluppo si usa `dev-issuer`: solo loopback, rifiuta ambienti diversi da development.
**Conseguenze.** Passare a VyrnCore Identity significa cambiare configurazione e
ricollegare le identità. I nuovi utenti vanno registrati con il loro `subject`
(nessun collegamento automatico per email).
