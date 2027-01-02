// The dialog that lists the views a presentation is shown in.

import { test, expect } from '@playwright/test';
import { WEB } from '../../playwright.config.js';
import { openSelection } from './library.js';

test.use({ baseURL: WEB, locale: 'en-US' });

// The selection sends what is typed to the search field. What is typed into a
// field of the dialog belongs in that field.
test('a field of the view list keeps the focus while it is typed into', async ({ page }) => {
  const searchField = await openSelection(page);
  await page.getByRole('button', { name: 'Edit views', exact: false }).click();

  const name = page.locator('.view-list-modal .view-row-header input[type="text"]').first();
  await name.fill('');
  await name.pressSequentially('Choir 2', { delay: 40 });

  await expect(name).toBeFocused();
  await expect(name).toHaveValue('Choir 2');
  await expect(searchField).toHaveValue('');
});
