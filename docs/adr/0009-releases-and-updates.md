# ADR 0009 — Release su GitHub e aggiornamento automatico
Stato: accettato, 2026-12-29.

**Pubblicazione.** `infrastructure/windows/publish-release.ps1`, dal PC di rilascio: la
chiave di firma Authenticode non è esportabile, quindi la CI non può usarla. Il flusso
`release.yml` si avvia solo a mano.

**Aggiornamento.** Plugin updater di Tauri: l'app legge `latest.json` dell'ultima release
del repository pubblico, senza credenziali, e installa solo pacchetti firmati con la chiave
in `%USERPROFILE%\.vyrncore\updater.key`. All'avvio, prima dell'accesso, installa da sola;
con l'app in uso avvisa e installa quando l'utente lo chiede.

**Chiave.** Senza password, accessibile al solo utente Windows, fuori dal repository. Chi la
ottiene e può pubblicare una release può distribuire codice a tutte le installazioni. Se si
perde, le installazioni esistenti vanno reinstallate a mano: conservarne una copia offline.

**Release vecchie.** Restano le ultime 3 (`-Keep`); i tag git non vengono cancellati.
