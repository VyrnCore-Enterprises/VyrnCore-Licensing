import { expect, test } from '@playwright/test';

test('a paid subscription order activates a licence that can be revoked', async ({ page }, info) => {
  await page.goto('/');
  await page.getByRole('button', { name: /Accedi/ }).click();
  await page.getByRole('button', { name: 'Test — Super Administrator' }).click();

  await page.getByRole('link', { name: 'Catalogo' }).click();
  await page.locator('summary', { hasText: 'Nuovo prodotto' }).click();
  await page.getByLabel('SKU', { exact: true }).fill('CLOUD-APP');
  await page.getByLabel('Nome prodotto').fill('App Cloud di prova');
  await page.getByLabel('Stato', { exact: true }).selectOption('active');
  await page.getByRole('button', { name: 'Crea prodotto' }).click();
  await page.getByLabel('Codice funzionalità').fill('max_users');
  await page.getByLabel('Descrizione funzionalità').fill('Utenti');
  await page.getByLabel('Limite (facoltativo)').fill('5');
  await page.getByRole('button', { name: 'Aggiungi funzionalità' }).click();
  await expect(page.getByText('limite 5 per unità')).toBeVisible();
  await page.getByLabel('Nome piano').fill('Mensile');
  await page.getByLabel('Fatturazione').selectOption('month');
  await page.getByRole('button', { name: 'Crea piano' }).click();
  await page.getByLabel('Nuovo prezzo per Mensile').fill('10');
  await page.getByRole('button', { name: 'Imposta prezzo' }).click();
  await expect(page.getByText(/10,00\s€/).first()).toBeVisible();

  await page.getByRole('link', { name: 'Clienti' }).click();
  await page.locator('summary', { hasText: 'Nuovo cliente' }).click();
  await page.getByLabel('Ragione sociale').fill('Abbonato di prova');
  await page.getByRole('button', { name: 'Crea cliente' }).click();
  await expect(page.getByRole('heading', { name: 'Abbonato di prova' })).toBeVisible();

  await page.getByRole('link', { name: 'Ordini' }).click();
  await page.getByRole('link', { name: 'Nuovo ordine' }).click();
  await page.getByLabel('Cliente', { exact: true }).selectOption({ label: 'Abbonato di prova' });
  const plan = page.getByLabel('Piano, riga 1');
  const option = plan.locator('option', { hasText: 'App Cloud di prova' });
  await plan.selectOption((await option.getAttribute('value'))!);
  await page.getByRole('button', { name: 'Calcola totali' }).click();
  await page.getByRole('button', { name: 'Crea ordine' }).click();
  await page.getByLabel('Importo').fill('12,20');
  await page.getByRole('button', { name: 'Registra pagamento' }).click();
  await expect(page.getByRole('button', { name: 'Segna evaso' })).toBeVisible();
  await page.screenshot({ path: info.outputPath('order.png'), fullPage: true });

  await page.getByRole('link', { name: 'Abbonamenti' }).click();
  await page.getByRole('link', { name: 'App Cloud di prova — Mensile' }).click();
  await expect(page.getByText(/Prossima fatturazione/)).toBeVisible();

  await page.getByRole('link', { name: 'Licenze' }).click();
  await expect(page.getByText('max_users')).toBeVisible();
  await page.getByRole('link', { name: 'App Cloud di prova' }).click();
  await page.getByRole('button', { name: 'Genera chiave' }).click();
  const key = await page.locator('code').innerText();
  const activate = () =>
    page.request.post('http://127.0.0.1:8080/licensing/v1/activate', {
      data: { key, device_id: 'e2e-device-0001', device_name: 'Portatile di prova' },
    });
  expect((await activate()).status()).toBe(200);
  await page.reload();
  // The browser session survives a reload in development.
  await expect(page.getByText('Portatile di prova')).toBeVisible();
  await page.screenshot({ path: info.outputPath('license.png'), fullPage: true });
  await page.getByRole('button', { name: 'Revoca', exact: true }).click();
  await page.getByRole('button', { name: 'Conferma revoca definitiva' }).click();
  await expect(page.getByText('Revocata').first()).toBeVisible();
  expect((await activate()).status()).toBe(403);

  await page.getByRole('link', { name: 'Contratti' }).click();
  await page.locator('summary', { hasText: 'Nuovo contratto' }).click();
  await page.getByLabel('Titolo', { exact: true }).fill('Assistenza annuale');
  await page.getByLabel('Cliente', { exact: true }).selectOption({ label: 'Abbonato di prova' });
  await page.getByLabel('Data di inizio').fill('2030-01-01');
  await page.getByRole('button', { name: 'Crea contratto' }).click();
  await expect(page.getByText('Revisione 1')).toBeVisible();

  await page.getByRole('link', { name: 'Dashboard' }).click();
  await expect(page.getByText('Abbonamenti attivi')).toBeVisible();
  await page.screenshot({ path: info.outputPath('dashboard.png'), fullPage: true });
});
