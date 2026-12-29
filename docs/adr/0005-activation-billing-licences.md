# ADR 0005 — Attivazione, rinnovi e licenze
Stato: accettato, 2026-12-29.

**Attivazione.** Un solo punto (`fulfilment`) attiva abbonamenti, licenze ed entitlement,
quando l'incassato copre il totale. Confermare un ordine a mano non attiva nulla.

**Rinnovi.** Ogni rinnovo è un ordine, emesso 14 giorni prima della scadenza. Se non è
pagato l'abbonamento diventa `past_due` (i diritti cessano subito, senza tolleranza) e dopo
30 giorni `expired`. Il prezzo concordato resta fisso; il cambio piano vale dal rinnovo
successivo, senza conguagli. Il codice promozionale vale solo sul primo ordine. Un elaboratore
orario, serializzato nel database, è sicuro anche con più server.

**Limite noto.** Un rinnovo pagato in parte resta aperto se l'abbonamento viene cancellato:
l'acconto va rimborsato a mano.

**Licenze.** Sola verifica online. Token firmati per l'uso offline si potranno aggiungere
senza cambiare il modello; oggi renderebbero la revoca non immediata.

**Pagamenti.** Registrazione manuale. `PaymentProvider` e `apply_event` (con protezione dai
duplicati) sono pronti; endpoint webhook, sandbox e checkout arrivano in Fase 5.
