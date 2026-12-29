# Test

`setup-db.ps1` scrive in `.env` le variabili `TEST_OWNER_DATABASE_URL` e
`TEST_APP_DATABASE_URL`. Ogni test API crea e poi elimina un proprio database e usa il
server con il ruolo limitato `commerce_app`.

```powershell
. .\infrastructure\dev\load-env.ps1; cargo test --workspace
```
```powershell
cd apps\desktop\src-tauri; cargo test
```
```powershell
cd apps\desktop; npm run typecheck; npm test
```
End-to-end (dopo `cargo build --workspace`; ricrea il database `commerce_e2e`; porte
5173, 8080 e 8090 libere):

```powershell
cd apps\desktop; $env:E2E_BROWSER_CHANNEL='chrome'; npx playwright test
```

| Livello | Dove | Copre |
|---|---|---|
| Unit | platform, api, desktop | configurazione, rate limit, PKCE, percorsi consentiti |
| API / sicurezza | backend/api/tests | token falsi, MFA, permessi, escalation, audit, input ostile |
| Concorrenza | backend/api/tests | ultimo Super Administrator, idempotenza, limite coupon |
| Motore commerciale | backend/api/tests/api/engine.rs | attivazione dopo pagamento, licenze, rinnovi, rimborsi, contratti |
| Porte separate | backend/api/tests/api/surfaces.rs | la porta pubblica non espone l'Admin API |
| Ripristino | infrastructure/backup/restore-test.sh | righe, sequenze, trigger, permessi e file identici |
| Carico | infrastructure/load/run.ps1 | vedi PERFORMANCE.md |
| Sito web | backend/api/tests/api/website.rs | isolamento, webhook contraffatti e ripetuti, checkout (provider simulato) |
| Analytics | backend/api/tests/api/analytics.rs | MRR, ARR, churn, filtri, CSV, PDF, permessi |
| Commercio | backend/api/tests/api/commerce.rs | totali, permessi sui prezzi, GDPR, allegati, dashboard |
| UI | src/App.test.tsx | login, sola lettura, conflitti |
| E2E | apps/desktop/e2e | accesso, impostazioni, utenti, audit |

Non coperto: macOS in locale, installer, carico, clic di login completo nell'app desktop
(il flusso PKCE è testato senza finestra), download degli allegati nella finestra desktop.
