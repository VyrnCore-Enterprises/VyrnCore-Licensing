# Prove di carico

`infrastructure/load/run.ps1`: database temporaneo, server release, 50 richieste
contemporanee per 10 s a scenario, 2.000 ordini e 200 clienti.

Esecuzione del 2026-12-29 su un PC Windows 11 (server, database e generatore insieme):

| Scenario | req/s | p50 ms | p95 ms | p99 ms | errori |
|---|---|---|---|---|---|
| catalogo pubblico | 19113 | 2 | 5 | 8 | 0 |
| verifica licenza (chiave ignota) | 12816 | 4 | 7 | 9 | 0 |
| dashboard | 3100 | 15 | 23 | 32 | 0 |
| elenco ordini | 2026 | 24 | 35 | 39 | 0 |
| report metriche | 4100 | 12 | 14 | 16 | 0 |
| creazione ordine (staff) | 2312 | 22 | 23 | 25 | 0 |
| checkout sito (bonifico) | 778 | 64 | 70 | 73 | 0 |

La stessa chiave di idempotenza inviata 50 volte insieme crea un solo ordine. Memoria
massima del server: 34 MB.

**Non misurato:** pagamento con carta (dipende da Stripe; al massimo 4 aperture di pagina
alla volta, le altre ricevono 503), grandi volumi di dati (anni di ordini), rete reale,
prove di durata. I numeri servono a confrontare versioni, non a dimensionare produzione.
