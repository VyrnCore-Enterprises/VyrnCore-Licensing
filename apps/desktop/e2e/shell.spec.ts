import { expect, test } from '@playwright/test';

test('navigation by keyboard, and the screens after the redesign', async ({ page }, info) => {
  await page.goto('/');
  await page.screenshot({ path: info.outputPath('login.png') });
  await page.getByRole('button', { name: /Accedi/ }).click();
  await page.getByRole('button', { name: 'Test — Super Administrator' }).click();
  await expect(page.getByRole('heading', { name: 'Dashboard' })).toBeVisible();
  await expect(page.getByText('Da controllare')).toBeVisible();
  await page.screenshot({ path: info.outputPath('dashboard.png') });

  await page.keyboard.press('Control+k');
  await page.getByLabel('Cerca una sezione').fill('ordi');
  await page.screenshot({ path: info.outputPath('palette.png') });
  await page.keyboard.press('Enter');
  await expect(page.getByRole('heading', { name: 'Ordini', exact: true })).toBeVisible();
  await page.screenshot({ path: info.outputPath('orders.png') });

  await page.setViewportSize({ width: 900, height: 600 });
  await page.getByRole('link', { name: 'Dashboard' }).click();
  await page.screenshot({ path: info.outputPath('narrow.png') });
});
