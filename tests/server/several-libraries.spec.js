// A song that lies in several libraries is one entry of the list, until it is
// changed in only some of them.

import { test, expect } from '@playwright/test';
import { adminApi, logIn } from './server.js';

const NAME = 'Zweimal vorhanden';

/// Two libraries with one song in each. The server gives each its own uuid, so
/// the two files are not the same byte for byte.
async function seedTwice() {
  const api = await adminApi();
  const tenant = (await (await api.get('/api/v1/me')).json()).tenants[0].tenant.uuid;
  const base = `/api/v1/tenants/${tenant}/libraries`;
  const libraries = [];
  for (const name of ['Gemeinde', 'Jugend']) {
    const known = (await (await api.get(base)).json()).find((library) => library.name === name);
    const library = known ?? (await (await api.post(base, { data: { name } })).json());
    // Whatever an earlier run left there goes back to what this one starts from.
    const index = (await (await api.get(`${base}/${library.uuid}/index`)).json()).entries;
    for (const entry of index) {
      await api.delete(`${base}/${library.uuid}/items/${entry.lineage}`);
    }
    const stored = await api.post(`${base}/${library.uuid}/items`, {
      multipart: { file: { name: `${NAME}.song`, mimeType: 'text/plain', buffer: Buffer.from(`#title: ${NAME}\n\nErste Fassung\n`) } },
    });
    expect(stored.ok(), await stored.text()).toBeTruthy();
    libraries.push(library.uuid);
  }
  const contents = async () => Promise.all(libraries.map(async (library) => {
    const [entry] = (await (await api.get(`${base}/${library}/index`)).json()).entries;
    return (await api.get(`/api/v1/tenants/${tenant}/versions/${entry.version}/content`)).text();
  }));
  /// How many songs there are in each.
  const items = async () => Promise.all(libraries.map(async (library) =>
    (await (await api.get(`${base}/${library}/index`)).json()).entries.length));
  return { contents, items };
}

test('one entry, changed everywhere stays one and changed in one place becomes two', async ({ page }) => {
  const { contents } = await seedTwice();
  const [firstUuid, secondUuid] = (await contents()).map((text) => /#uuid: (\S+)/.exec(text)[1]);
  expect(firstUuid).not.toBe(secondUuid);

  await logIn(page);
  const entries = page.locator('.selection_item', { hasText: NAME });
  await expect(entries).toHaveCount(1);
  // Two servers' libraries are both in the cloud, and nothing is on the device.
  await expect(entries.locator('.source-mark')).toHaveAttribute('title', 'In the cloud');
  await entries.click();
  await page.getByRole('button', { name: 'Edit', exact: true }).click();
  const editor = page.locator('.detail-editor-textarea');
  const dialog = page.getByRole('dialog');
  const save = page.locator('.detail-editor-actions').getByRole('button', { name: 'Save', exact: true });

  // Everywhere, which is what the dialog offers first.
  await editor.fill((await editor.inputValue()).replace('Erste Fassung', 'Zweite Fassung'));
  await save.click();
  await expect(dialog.getByRole('checkbox')).toHaveCount(2);
  await dialog.getByRole('button', { name: 'Save' }).click();
  await expect(page.getByText('Saved', { exact: true })).toBeVisible();
  await expect(entries).toHaveCount(1);
  await expect.poll(async () => (await contents()).filter((text) => text.includes('Zweite Fassung')).length, { timeout: 40000 }).toBe(2);
  const after = await contents();
  expect(after[0]).toContain(firstUuid);
  expect(after[1]).toContain(secondUuid);
  await expect(entries).toHaveCount(1);

  // Thinking better of it changes nothing.
  await editor.fill((await editor.inputValue()).replace('Zweite Fassung', 'Dritte Fassung'));
  await save.click();
  await dialog.getByRole('button', { name: 'Cancel' }).click();
  await expect(entries).toHaveCount(1);
  await expect(editor).toHaveValue(/Dritte Fassung/);

  // In one of the two.
  await save.click();
  await dialog.getByRole('checkbox', { name: /Gemeinde/ }).uncheck();
  await dialog.getByRole('button', { name: 'Save' }).click();
  await expect(entries).toHaveCount(2);
  await expect(entries.getByRole('img', { name: 'In the cloud' })).toHaveCount(2);
  // What was changed is what stays open, also once it has a new version.
  await expect(editor).toHaveValue(/Dritte Fassung/);
  await expect.poll(async () => (await contents())[1], { timeout: 40000 }).toContain('Dritte Fassung');
  expect((await contents())[0]).toContain('Zweite Fassung');
  await expect(entries).toHaveCount(2);
  await expect(editor).toHaveValue(/Dritte Fassung/);

  // And each of the two opens as itself.
  const shown = [];
  for (const index of [0, 1]) {
    await entries.nth(index).click();
    await expect(entries.nth(index)).toHaveClass(/selection_item-active/);
    await page.waitForTimeout(300);
    shown.push(/(\S+) Fassung/.exec(await editor.inputValue())[1]);
  }
  expect(shown.sort()).toEqual(['Dritte', 'Zweite']);
});

test('a song is deleted from the libraries it is to go from', async ({ page }) => {
  const { items } = await seedTwice();
  await logIn(page);
  const entries = page.locator('.selection_item', { hasText: NAME });
  await expect(entries).toHaveCount(1);
  await entries.click();
  const dialog = page.getByRole('dialog');

  await page.locator('#delete-element').click();
  await expect(dialog.getByRole('checkbox')).toHaveCount(2);
  // Nothing is deleted that nobody has ticked.
  await expect(dialog.getByRole('checkbox', { checked: true })).toHaveCount(0);
  await expect(dialog.getByRole('button', { name: 'Delete' })).toBeDisabled();
  await dialog.getByRole('checkbox', { name: /Gemeinde/ }).check();
  await dialog.getByRole('button', { name: 'Delete' }).click();
  await expect.poll(items).toEqual([0, 1]);
  await expect(entries).toHaveCount(1);

  // The one that is left is asked about by itself.
  await page.locator('#delete-element').click();
  const question = page.getByRole('alertdialog');
  await question.getByRole('button', { name: 'Cancel' }).click();
  await page.locator('#delete-element').click();
  await question.getByRole('button', { name: 'Yes' }).click();
  await expect.poll(items).toEqual([0, 0]);
  await expect(entries).toHaveCount(0);
  await page.reload();
  await expect(page.locator('#searchinput')).toBeVisible();
  await expect(entries).toHaveCount(0);
});
