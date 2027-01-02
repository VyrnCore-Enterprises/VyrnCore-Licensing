# Changelog

## [Unreleased]
### Difetti minori
- Un ordine rimborsato per intero non conta più nelle vendite (report e dashboard) nemmeno
  se era già evaso. Vale anche per i periodi passati.
- Riattivare un abbonamento con il periodo finito e senza rinnovo automatico lo chiude come
  scaduto, invece di metterlo «Da pagare».
### Schermate
- Le licenze emesse da un ordine hanno l'evento «Emessa» nello storico (le licenze già
  emesse restano senza).
- Finestra stretta: i pulsanti di riga restano visibili nelle tabelle.
- IVA e valore del contratto senza decimali superflui («22», non «22.0000»).
- «Il mio account» mostra il nome del ruolo.
### Interfaccia
- Ogni stato dell'ordine ha il suo colore.
- Moduli: campi obbligatori segnati con *, campi e menu alla stessa altezza.
- Nuovo ordine: «Calcola totali» è il pulsante principale, «Rimuovi» compare solo con più
  righe e viene detto se non ci sono piani nella valuta scelta.
- Sconti e codici promozionali hanno lo stato vuoto.
- Dashboard: indicatori in griglia; «Ordini in attesa» e «Pagamenti falliti» aprono
  l'elenco già filtrato. Le intestazioni delle colonne di importi sono allineate ai valori.
- Ricerca e filtro affiancati; numeri d'ordine e date non vanno più a capo.
- Importi sempre con il separatore delle migliaia; date e ore senza secondi.
- «Usa il residuo» compila l'importo quando si registra un pagamento.
- Nelle pagine degli ordini non compaiono più due pulsanti per creare un ordine.
### Corretto
- Un rinnovo pagato in parte non si può più incassare (né aprire sul sito) dopo la fine
  dell'abbonamento; un incasso già in arrivo non viene più registrato come «Rinnovo pagato».
- Il rimborso totale che annulla un ordine libera il coupon, come l'annullamento manuale.
- Il rinvio manuale di un webhook viene registrato nell'audit.
- Un contratto che scade l'ultimo giorno del mese resta a fine mese anche dopo il rinnovo.
- Con i pagamenti differiti (es. addebito SEPA) il sito non apre più una seconda pagina di
  pagamento mentre il primo è in elaborazione: `409 payment_processing` (migrazione 0006).
- La pagina dell'abbonamento toglie i rimborsi dall'importo incassato.
- Non si cambia il tipo di un bundle con contenuti (né si trasforma in bundle un suo
  componente): le vecchie componenti continuavano a concedere licenze.
- Report: «oggi» segue l'ora italiana anche in estate (tra mezzanotte e l'una il periodo
  predefinito si fermava al giorno prima).

### Sicurezza
- I webhook in uscita rifiutano anche gli indirizzi CGNAT, multicast, riservati e IPv4
  privati nascosti in IPv6 (NAT64, 6to4).

### Server
- Deploy su un solo server con PostgreSQL (TLS) e Keycloak: `infrastructure/deploy/vps/`.
- La release può includere l'indirizzo del server (variabili del repository).

### Uso quotidiano e sicurezza
- Gli elenchi non si fermano più a 500 righe: si leggono a pagine («Carica altri») e
  ordini, pagamenti, abbonamenti, licenze, diritti e contratti hanno la ricerca.
- I menu di scelta di clienti e prodotti hanno la ricerca quando le voci sono più di 50:
  si raggiunge qualsiasi record, anche oltre i primi 500.
- Sessione scaduta: si torna alla schermata di accesso, con il motivo.
- Ctrl+K cerca anche clienti e prodotti.
- «Avvia con Windows» nel menu dell'area di notifica: parte senza aprire la finestra.
- La finestra ricorda posizione e dimensioni.
- Server: `commerce-api rotate-data-key` cambia la chiave di cifratura.

### Desktop, installer e grafica
- L'installer e la disinstallazione chiudono l'app prima di toccarne i file (`--quit`).
- Icona dell'applicazione anche sul programma di disinstallazione.
- Tema chiaro, scuro o come Windows.
- Moduli di creazione richiudibili, ricerca, stati vuoti e di caricamento, ritorno all'elenco.

### Desktop 0.3.0
- Nuova icona.
- Release automatica dopo ogni CI verde su `main`.
- Aggiornamento automatico dalle release di GitHub, con pacchetti firmati.
- Pubblicazione delle release con eliminazione di quelle vecchie.
### Desktop 0.2.0
- Nuova grafica: navigazione per gruppi, barra superiore, ricerca con Ctrl+K, dashboard
  riorganizzata, avvisi.
- Icona nell'area di notifica, notifiche di Windows per nuovi ordini e pagamenti, una sola
  istanza.
- Installer Windows in italiano, firmato VyrnCore S.r.l.s.; indirizzi del server
  configurabili al primo avvio.
- macOS sospeso.

### Aggiunto — Fase 6 (Hardening)
- Porte separate per staff e pubblico, indirizzo del client dietro proxy, arresto ordinato,
  comando `healthcheck`.
- Script di backup, ripristino e prova di ripristino; prova di carico.
- Pipeline di rilascio con firma; file di deployment (Compose e Caddy).

### Sicurezza
- Controllo DNS dei webhook in uscita; limite alle chiamate contemporanee al provider.

### Aggiunto — Fase 5 (Website Integration)
- API `/public/v1` per il sito: catalogo, profilo, checkout, ordini, abbonamenti, licenze.
- Pagamenti con Stripe Checkout e webhook verificati.
- Webhook firmati verso il sito, con ritentativi.
- Schermata Integrazioni e collegamento dell'account web ai clienti (migrazione 0005).

### Corretto
- Un incasso notificato dopo il fallimento del pagamento non viene più perso.

### Aggiunto — Fase 4 (Analytics)
- MRR, ARR, movimenti e churn; storico dei periodi pagati (migrazione 0004).
- Report con filtri (vendite, incassi, abbonamenti, rinnovi, clienti, prodotti,
  commercialista) ed esportazione CSV e PDF.
- MRR e ARR in dashboard.

### Cambiato
- Allegati ed esportazioni si salvano nella cartella Download dall'app desktop.

### Aggiunto — Fase 3 (Commercial Engine)
- Pagamenti (registrazione manuale, riconciliazione, rimborsi) e interfaccia provider.
- Abbonamenti con prova, rinnovi, sospensione, cambio piano e scadenze automatiche.
- Licenze con attivazioni e API `/licensing/v1`; funzionalità ed entitlement.
- Contratti con allegati, rinnovi e revisioni.

### Corretto
- Una nuova migrazione ora fa ricompilare il server che la incorpora.

### Aggiunto — Fase 2 (Core Commerce)
- Catalogo con categorie, bundle e allegati; piani e storico prezzi; sconti e codici.
- Clienti con indirizzi, codice fiscale cifrato e anonimizzazione GDPR.
- Ordini idempotenti con totali calcolati dal server e cronologia degli stati.
- Dashboard delle vendite.
- Nuove variabili obbligatorie: `DATA_ENCRYPTION_KEY` (e `ASSET_DIR` fuori da development).

### Aggiunto — Fase 1 (Foundation)
- Schema `commerce` con ruoli database a privilegio minimo e audit log immutabile.
- Admin API `/admin/v1`: account, utenti, ruoli, impostazioni, audit, OpenAPI.
- Autenticazione OIDC, RBAC, verifica MFA, rate limiting.
- Provider di identità locale per sviluppo e test.
- Applicazione desktop con design system scuro e login PKCE.
- Test unitari, API, sicurezza, concorrenza ed end-to-end; workflow CI.
