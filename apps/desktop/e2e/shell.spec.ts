import { expect, test } from '@playwright/test';

const pages = ['Ordini', 'Pagamenti', 'Clienti', 'Catalogo', 'Prezzi e piani', 'Licenze', 'Report', 'Integrazioni', 'Impostazioni'];

test('navigation by keyboard, both themes, every section', async ({ page }, info) => {
  await page.goto('/');
  await page.getByRole('button', { name: /Accedi/ }).click();
  await page.getByRole('button', { name: 'Test — Super Administrator' }).click();
  await expect(page.getByRole('heading', { name: 'Dashboard' })).toBeVisible();

  await page.keyboard.press('Control+k');
  await page.getByLabel('Cerca sezioni, clienti e prodotti').fill('ordi');
  await page.keyboard.press('Enter');
  await expect(page.getByRole('heading', { name: 'Ordini', exact: true })).toBeVisible();

  for (const theme of ['dark', 'light']) {
    await page.emulateMedia({ colorScheme: theme as 'dark' | 'light' });
    await expect(page.locator('html')).toHaveAttribute('data-theme', theme);
    await page.getByRole('link', { name: 'Dashboard' }).click();
    await page.screenshot({ path: info.outputPath(`${theme}-dashboard.png`) });
    for (const name of pages) {
      await page.getByRole('navigation').getByRole('link', { name }).click();
      await expect(page.getByRole('heading', { level: 1, name, exact: true })).toBeVisible();
      await page.screenshot({ path: info.outputPath(`${theme}-${name}.png`) });
    }
  }

  // The choice made in the application wins over Windows, and is remembered.
  await page.getByRole('button', { name: 'Cambia aspetto' }).click();
  await page.emulateMedia({ colorScheme: 'dark' });
  await expect(page.locator('html')).toHaveAttribute('data-theme', 'light');
  await page.reload();
  await expect(page.locator('html')).toHaveAttribute('data-theme', 'light');
});
