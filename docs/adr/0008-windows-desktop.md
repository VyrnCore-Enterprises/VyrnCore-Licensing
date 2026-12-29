# ADR 0008 — Desktop solo Windows, installer e firma propria
Stato: accettato, 2026-12-29. Modifica il requisito «Windows e macOS».

**Solo Windows.** macOS è sospeso su richiesta del committente: tolto da CI e rilascio.
Il codice resta compatibile con Tauri e si può riattivare.

**Installer.** NSIS in italiano, per singolo utente (senza diritti di amministratore), con
disinstallazione. Chiudere la finestra lascia l'app nell'area di notifica; «Esci e chiudi
tutto» termina ogni suo processo.

**Firma autoprodotta.** `infrastructure/windows/build-installer.ps1` crea nel profilo
Windows un certificato «VyrnCore S.r.l.s.» con chiave non esportabile. Prova l'integrità
dei file, **non** rende attendibile l'editore: SmartScreen avvisa comunque. L'installer
propone (predefinito: No) di considerarlo attendibile per l'utente; la disinstallazione lo
rimuove. Chi avesse la chiave privata potrebbe firmare software accettato dai PC che hanno
risposto Sì: il PC che compila va protetto. Per la distribuzione a terzi serve un
certificato di un'autorità riconosciuta (`release.yml`).

**Indirizzi del server.** Si possono inserire al primo avvio; https obbligatorio, http solo
verso lo stesso computer. Il cambio è consentito solo senza sessione aperta.

## Aggiunta: avvio e finestra
`tauri-plugin-autostart` scrive la voce nel registro dell'utente solo se lo si sceglie, con
`--hidden`; il disinstallatore la rimuove. `tauri-plugin-window-state` salva posizione e
dimensioni, non la visibilità. Sono plugin ufficiali Tauri, usati solo dal processo Rust.
