# VyrnCore Commerce

Centro di gestione commerciale dell'ecosistema VyrnCore: applicazione desktop
(Tauri 2 + React) e API Rust su PostgreSQL.

**Stato: Fase 6 (Hardening), in locale; non ancora in produzione.** Disponibili accesso e ruoli, audit, dashboard,
catalogo, prezzi e sconti, clienti, ordini, pagamenti, abbonamenti, licenze,
entitlement, contratti, report e API per il sito. Deployment e firma sono predisposti ma non eseguiti: vedi [ROADMAP](docs/ROADMAP.md).

## Avvio in sviluppo (Windows)
Requisiti: Rust stable, Visual Studio C++ Build Tools, PostgreSQL 16+, Node 24, WebView2.

```powershell
cd apps\desktop; npm ci; cd ..\..
```
Mettere in `.env` la riga `PG_SUPERUSER_PASSWORD=...` (password dell'utente `postgres`
locale), poi:

```powershell
.\infrastructure\dev\setup-db.ps1
```
```powershell
.\infrastructure\dev\start.ps1
```
Al login scegliere **Test — Super Administrator**. L'identità di sviluppo non chiede
password: esiste solo per l'uso locale.

## Documentazione
[Architettura](docs/ARCHITECTURE.md) · [Requisiti](docs/REQUIREMENTS.md) ·
[Database](docs/DATABASE.md) · [API](docs/API.md) · [Sicurezza](docs/SECURITY.md) ·
[Test](docs/TESTING.md) · [Deployment](docs/DEPLOYMENT.md) ·
[Integrazioni](docs/INTEGRATIONS.md) · [Roadmap](docs/ROADMAP.md) ·
[Changelog](CHANGELOG.md) · [ADR](docs/adr/)

## Installer Windows
Vedi [docs/DEPLOYMENT.md](docs/DEPLOYMENT.md#desktop-windows) e [ADR 0008](docs/adr/0008-windows-desktop.md).

Ancora in sviluppo
