# ADR 0001 — Monolite modulare in Rust
Stato: accettato, 2026-12-29.

**Contesto.** Molti domini che condividono transazioni (ordine, pagamento, licenza).
**Decisione.** Un solo processo (Axum) e un database; confini di modulo nel codice.
**Conseguenze.** Transazioni semplici, un solo deployment. Se un modulo dovrà scalare
da solo si estrarrà allora.
