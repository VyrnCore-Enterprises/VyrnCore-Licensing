# Deployment

Stato: predisposto e **non ancora eseguito**. Nessun ambiente staging o production esiste;
Docker, Caddy e le pipeline non sono stati provati (non disponibili sulla macchina di
sviluppo).

## Cosa serve
- Un server Linux con Docker e due nomi DNS (API pubblica e API dello staff).
- PostgreSQL 18 gestito, con TLS e ripristino a un istante (PITR).
- Il provider di identità (MFA, claim `amr`) e un secret manager.
- Certificati di firma Windows e Apple per gli installer.

## Server
`infrastructure/deploy/`: API, proxy Caddy con TLS automatico, migrazioni separate.

1. Creare database e ruoli `commerce_owner` (migrazioni) e `commerce_app` (runtime).
2. Copiare `production.env.example` in `production.env`; creare `migrate.env` con
   `MIGRATION_DATABASE_URL`. Con un'autorità privata aggiungere `sslrootcert` all'URL.
3. `docker compose --env-file production.env run --rm migrate`
4. Una volta: `docker compose --env-file production.env run --rm api bootstrap-admin <subject> <email> <nome>`
5. `docker compose --env-file production.env up -d`
6. Controllare: `https://<PUBLIC_DOMAIN>/health/ready` risponde 200;
   `https://<PUBLIC_DOMAIN>/admin/v1/me` risponde 404; il dominio admin risponde 403 da fuori.

Il server ha due porte: pubblica (`PUBLIC_BIND`: `/public`, `/webhooks`, `/licensing`) e
staff (`ADMIN_BIND`: `/admin`). `TRUST_PROXY_HEADERS=true` solo dietro il proprio proxy.
La restrizione per IP richiede che Docker conservi l'indirizzo del client: verificarlo
al punto 6 (con IPv6 o userland-proxy può non accadere).

Aggiornamento: backup, `migrate`, `up -d --build`. Le migrazioni vanno solo avanti: per
tornare indietro si ripristina il backup. Mai usare `dev-issuer` o dati di prova.

## Desktop e firma
`.github/workflows/release.yml` (tag `v*`) costruisce, firma e verifica gli installer
Windows (NSIS) e macOS (DMG notarizzato). Variabili e segreti sono elencati in testa al
file; senza firma la pipeline fallisce. Proteggere l'environment GitHub `release` con
approvazione manuale. I certificati Windows rilasciati da giugno 2023 stanno di norma su
HSM: usare Azure Artifact Signing (o `signCommand` del proprio fornitore); il PFX vale
solo per certificati esportabili. Anche firmato, un programma nuovo può ricevere l'avviso
SmartScreen. Aggiornamento automatico: non implementato.

## Backup e ripristino
Script in `infrastructure/backup/` (bash con `pg_dump`/`pg_restore` 18).
- Ogni giorno: `bash backup.sh` (database e allegati, con checksum); copiare altrove, cifrato.
- Ogni mese: `bash restore-test.sh`, che ripristina in un database temporaneo e confronta.
- Disastro: creare ruoli e database vuoto, `bash restore.sh <cartella>`, poi avviare il server.
- `DATA_ENCRYPTION_KEY` **non** è nel backup: conservarla a parte. Senza, i codici fiscali
  e i segreti dei webhook sono persi.
- Obiettivi proposti, da confermare: RPO 24 h coi soli script (minuti con PITR), RTO 4 h.
