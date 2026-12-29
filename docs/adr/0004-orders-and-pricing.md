# ADR 0004 — Ordini, prezzi e idempotenza
Stato: accettato, 2026-12-29.

**Decisioni.**
- Il client invia solo piani e quantità; il server calcola i totali e li copia sull'ordine.
- I prezzi non si sovrascrivono: un nuovo prezzo chiude il precedente.
- La chiave di idempotenza è inserita nella stessa transazione dell'ordine: una richiesta
  concorrente attende e riceve lo stesso ordine; un errore libera la chiave.
- I numeri d'ordine vengono da una sequenza: univoci, ma **possono avere buchi**. Non sono
  una numerazione fiscale.
- Rimborsi e incassi appartengono al modulo pagamenti (Fase 3).
