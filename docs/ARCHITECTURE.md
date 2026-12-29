# Architettura

## Forma generale
Monolite modulare in Rust, un solo database PostgreSQL (schema `commerce`),
client desktop Tauri 2 + React. Nessun microservizio, nessun broker: non servono ancora.

```
 Desktop (Tauri: React + core Rust)          Sito web VyrnCore (Fase 5)
        |  HTTPS + token OIDC                        |  HTTPS
        v                                            v
  Admin API /admin/v1  (privata)        Public API /public/v1 (listener separato)
        \______________ moduli di dominio ____________/
                               |
                          PostgreSQL
  Provider OIDC (VyrnCore Identity; in sviluppo: dev-issuer locale)
```

## Stack e versioni verificate (2026-12-29)
| Componente | Versione |
|---|---|
| Rust (stable) | 1.101 |
| Axum / Tokio / SQLx | 0.8 / 1.55 / 0.9 |
| PostgreSQL | 18 (compatibile 16+) |
| Tauri | 2.13 |
| React / TypeScript / Vite / Tailwind | 19.3 / 7.1 / 8.4 / 4.3 |
| Node.js | 24 |

Le versioni esatte sono bloccate in `Cargo.lock` e `package-lock.json`.
Python non è usato: non c'è ancora un caso che lo giustifichi. gRPC nemmeno.

## Struttura del repository
```
apps/desktop/            UI React, design system (src/ds), core Tauri (src-tauri)
backend/platform/        configurazione, database, autenticazione, RBAC, audit
backend/api/             server HTTP, moduli, test di integrazione
integrations/identity/   dev-issuer OIDC (solo sviluppo)
database/migrations/     migrazioni SQL versionate
infrastructure/          script di sviluppo, Docker
docs/                    documentazione e ADR
```
I moduli di dominio (products, pricing, orders, …) entrano in `backend/api/src/modules/`
quando vengono realizzati; diventano crate separati solo se i confini lo richiedono.

## Regole di dipendenza
- `api` dipende da `platform`, mai il contrario.
- Un modulo non accede alle tabelle di un altro: usa le sue funzioni. Niente cicli.
- Operazioni di scrittura: dati e audit nella **stessa transazione**.

## Integrazione sito (predisposizione)
La Public API sarà un router e un listener distinti, con proprie credenziali
(client credentials), idempotency key, rate limiting e webhook firmati. Non riusa
gli endpoint amministrativi.

## Flusso di autenticazione
1. Il core Tauri apre il browser di sistema (Authorization Code + PKCE, redirect loopback).
2. I token restano nel processo Rust, mai nella webview.
3. La webview chiede al core di chiamare l'API (`api_request`, solo `/admin/v1/`).
4. L'API valida il token e legge ruoli e permessi **dal proprio database**.

Vedi gli ADR in `docs/adr/`.
