# Deployment

Stato: predisposto e **non ancora eseguito**. Nessun ambiente staging o production esiste;
Docker non è disponibile sulla macchina di sviluppo: le prove avvengono su GitHub Actions.

## Cosa serve
- Un server Linux con Docker e due nomi DNS (API pubblica e API dello staff).
- PostgreSQL 18 gestito, con TLS e ripristino a un istante (PITR).
- Il provider di identità (MFA, claim `amr`) e un secret manager.
- Per distribuire a terzi, un certificato di firma Windows riconosciuto.

## Tutto su un solo server (VPS con Keycloak)
`infrastructure/deploy/vps/` aggiunge PostgreSQL 18 (con TLS) e Keycloak. Serve un server
Linux con Docker, `openssl` e almeno 4 GB di memoria, le porte 80 e 443 aperte, e tre nomi
DNS che puntano al server, per esempio `accesso.`, `admin-api.` e `api.` del tuo dominio.

```bash
git clone https://github.com/VyrnCore-Enterprises/VyrnCore-Licensing.git
cd VyrnCore-Licensing/infrastructure/deploy
bash vps/setup.sh accesso.esempio.it admin-api.esempio.it api.esempio.it "203.0.113.7/32"
docker compose build api
docker compose run --rm migrate
docker compose up -d
bash vps/keycloak.sh
bash vps/first-admin.sh tu@esempio.it Nome Cognome
```

- L'ultimo argomento di `setup.sh` elenca gli indirizzi (ufficio o VPN) da cui si usano
  l'applicazione dello staff e la console di Keycloak (`https://accesso.esempio.it/admin`,
  utente `admin`, password in `keycloak.env`).
- Copiare subito `DATA_ENCRYPTION_KEY` fuori dal server.
- Al primo accesso si cambia la password e si configura il codice monouso; se Commerce
  risponde che serve l'autenticazione a più fattori, uscire e accedere di nuovo.
- Ogni accesso chiede password e codice; dura una giornata di lavoro (8 ore).
- Per un altro utente: crearlo nella console (realm `vyrncore`), poi abilitarlo in Commerce
  con il suo ID.
- Backup: `bash vps/backup.sh /percorso`, da pianificare e copiare fuori dal server.
- Aggiornamento: backup, `git pull`, `docker compose build api`,
  `docker compose run --rm migrate`, `docker compose up -d`.

**Indirizzo dentro l'applicazione.** Quando il server risponde, nel repository GitHub
(Settings, Secrets and variables, Actions, Variables) creare `COMMERCE_API_URL`
(`https://admin-api.esempio.it`) e `OIDC_ISSUER`
(`https://accesso.esempio.it/realms/vyrncore`). La release successiva li ha già impostati.
Sono indirizzi pubblici, non segreti.

La configurazione è provata dal workflow «Deployment test» (database, Keycloak, API e un
accesso completo), non ancora su un server vero con certificati pubblici.

## Server con database gestito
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

## Rotazione della chiave di cifratura
Cifra codici fiscali e segreti dei webhook con una chiave nuova. O tutto o niente: con la
chiave attuale sbagliata non cambia nulla.

1. Fare il backup e fermare l'API: `docker compose --env-file production.env stop api`.
2. Nella shell, senza scriverle nella cronologia, esportare `DATA_ENCRYPTION_KEY` (attuale)
   e `NEW_DATA_ENCRYPTION_KEY` (`openssl rand -hex 32`).
3. `docker compose --env-file production.env run --rm -e DATA_ENCRYPTION_KEY -e NEW_DATA_ENCRYPTION_KEY migrate rotate-data-key`
4. Mettere la chiave nuova in `production.env` e nel secret manager, poi `up -d`.

Conservare la chiave vecchia finché esistono backup fatti prima della rotazione.
Il comando è coperto da un test; la procedura con Docker non è stata provata.

## Desktop (Windows)
Installer firmato con il certificato proprio (ADR 0008), sul PC di rilascio:

```powershell
powershell -ExecutionPolicy Bypass -File infrastructure\windows\build-installer.ps1
```

Produce `dist-installer\` con installer, certificato pubblico e checksum. Gli indirizzi si
possono fissare prima con `COMMERCE_API_URL`, `OIDC_ISSUER`, `OIDC_CLIENT_ID`; altrimenti
l'app li chiede al primo avvio. L'app è solo il client: serve un server Commerce
raggiungibile. Per la distribuzione a terzi, `.github/workflows/release.yml` (tag `v*`) usa
un certificato di un'autorità riconosciuta. 

Dopo ogni CI verde su `main` la release parte da sola (una volta eseguito
`infrastructure\windows\setup-release-secrets.ps1`). Per pubblicare a mano: alzare la versione (`tauri.conf.json`, `Cargo.toml`, `package.json`), fare
commit e push, poi:

```powershell
powershell -ExecutionPolicy Bypass -File infrastructure\windows\publish-release.ps1
```

Le app installate si aggiornano da quella release (ADR 0009).

## Backup e ripristino
Script in `infrastructure/backup/` (bash con `pg_dump`/`pg_restore` 18).
- Ogni giorno: `bash backup.sh` (database e allegati, con checksum); copiare altrove, cifrato.
- Ogni mese: `bash restore-test.sh`, che ripristina in un database temporaneo e confronta.
- Disastro: creare ruoli e database vuoto, `bash restore.sh <cartella>`, poi avviare il server.
- `DATA_ENCRYPTION_KEY` **non** è nel backup: conservarla a parte. Senza, i codici fiscali
  e i segreti dei webhook sono persi.
- Obiettivi proposti, da confermare: RPO 24 h coi soli script (minuti con PITR), RTO 4 h.
