# ADR 0009 — Release su GitHub e aggiornamento automatico
Stato: accettato, 2026-12-29.

**Pubblicazione.** `release.yml` dopo ogni CI verde su `main`, con
`publish-release.ps1` (utilizzabile anche a mano). La versione è quella di `tauri.conf.json`
se nuova, altrimenti l'ultima release + 1 sull'ultima cifra.

**Chiavi su GitHub.** La chiave di aggiornamento e un certificato Authenticode esportabile
stanno nei segreti dell'ambiente `release`, usabile solo da `main`, caricati una volta con
`setup-release-secrets.ps1`. Di conseguenza chi può modificare `main` può distribuire codice
a tutte le installazioni: proteggere il ramo e gli accessi al repository.

**Aggiornamento.** Plugin updater di Tauri: l'app legge `latest.json` dell'ultima release
del repository pubblico, senza credenziali, e installa solo pacchetti firmati con la chiave
in `%USERPROFILE%\.vyrncore\updater.key`. All'avvio, prima dell'accesso, installa da sola;
con l'app in uso avvisa e installa quando l'utente lo chiede.

**Chiave.** Senza password, accessibile al solo utente Windows, fuori dal repository. Chi la
ottiene e può pubblicare una release può distribuire codice a tutte le installazioni. Se si
perde, le installazioni esistenti vanno reinstallate a mano: conservarne una copia offline.

**Release vecchie.** Restano le ultime 3 (`-Keep`); i tag git non vengono cancellati.
