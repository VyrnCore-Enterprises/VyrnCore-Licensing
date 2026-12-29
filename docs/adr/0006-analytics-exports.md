# ADR 0006 — Metriche ricorrenti ed esportazioni
Stato: accettato, 2026-12-29.

**Fonte.** `subscription_periods` registra ogni periodo pagato con il valore mensile (prezzo
× quantità ÷ mesi, IVA esclusa). Per i dati precedenti la migrazione conosce solo il periodo
in corso: lo storico di churn e MRR parte da lì.

**Definizioni.** MRR: somma dei periodi in corso a una data. ARR: MRR × 12. Churn %:
abbonamenti paganti a inizio periodo non più paganti alla fine e non `past_due`, sul totale
iniziale. Chi è `past_due` è «a rischio», non perso. Il confronto è tra i due estremi: chi
entra ed esce dentro il periodo non compare. Le prove gratuite non contano. Un abbonamento
sospeso continua a contare. Valute separate, nessuna conversione.

**Limiti.** Un periodo passato con pagamento arretrato viene ricontato secondo lo stato di
oggi. Un pagamento registrato in ritardo sposta lo storico del periodo che copre.

**Esportazioni.** Il server produce CSV (`;`, virgola decimale, UTF-8 con BOM, formule
neutralizzate) e PDF (`pdf-writer`, solo scrittura, font standard: fuori da Windows-1252
compare `?`). Massimo 5000 righe, altrimenti errore. Ogni esportazione è nell'audit.

**Salvataggio sul desktop.** Comando `save_file`: solo nella cartella Download, solo
CSV/PDF/immagini, senza sovrascrivere. Vale anche per gli allegati.
