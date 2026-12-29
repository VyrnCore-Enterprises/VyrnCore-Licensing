# ADR 0002 — PostgreSQL, SQL esplicito e importi decimali
Stato: accettato, 2026-12-29.

**Decisione.** SQLx con SQL scritto a mano e parametri vincolati; schema `commerce`;
ruolo runtime separato dal proprietario; importi `numeric(19,4)` ↔ `rust_decimal`.
UUID generati dal database (`gen_random_uuid`) per restare compatibili con PostgreSQL 16+.
**Conseguenze.** Nessun ORM; i vincoli stanno nel database oltre che nel codice.
