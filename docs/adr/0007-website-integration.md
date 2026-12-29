# ADR 0007 — Integrazione col sito e pagamenti
Stato: accettato, 2026-12-29.

**Identità dei clienti.** Il sito autentica i clienti sullo stesso provider OIDC, con un
`aud` diverso da quello dello staff. Commerce ricava il cliente solo da `iss`+`sub` del
token: nessuna richiesta può nominare un cliente. Alternativa scartata: chiave del server
del sito con l'id cliente nella richiesta (l'isolamento dipenderebbe dal sito). Nessun
collegamento automatico per email: un cliente già in anagrafica lo collega lo staff.

**Provider.** Stripe Checkout (pagina ospitata) come primo adattatore: nessun dato carta
passa da Commerce e l'interfaccia `PaymentProvider` permette di sostituirlo. Senza chiavi
il pagamento con carta è disattivato. **Non ancora provato contro Stripe reale.**

**Importi.** La pagina di pagamento chiede il residuo dell'ordine calcolato dal server. Il
webhook è accettato solo con firma valida, recente, importo e valuta uguali; ogni evento
una volta sola. Denaro arrivato su un ordine annullato viene registrato (da rimborsare) e
non attiva nulla.

**Rinnovi.** Nessun addebito automatico: il cliente paga l'ordine di rinnovo dal sito.

**Webhook in uscita.** Accodati da trigger nella stessa transazione del fatto, firmati
HMAC-SHA256 (`Commerce-Signature: t=…,v1=…` su `t.corpo`), solo identificativi. Ritentati
con attesa crescente (12 tentativi). La consegna è «almeno una volta» e senza ordine
garantito: il sito deve ignorare gli `id` già visti e rileggere lo stato dall'API.

**Limiti noti.** I rimborsi fatti nel pannello Stripe vanno registrati anche in Commerce.
Gli ordini web non pagati restano in attesa (e consumano l'eventuale coupon) finché lo
staff non li annulla. Gli URL dei webhook che risolvono a indirizzi privati non sono
rilevati: li configura solo un amministratore.
