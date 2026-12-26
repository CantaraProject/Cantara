// The stress test — `docs/specs/0012-stress-test.md`.
//
// Separate from `playwright.config.js` because it brings a display of its own,
// with monitors that can be unplugged, and starts the whole program on it
// instead of the network side alone. It also takes as long as it is told to:
//
//   CANTARA_STRESS_MINUTES=30 CANTARA_STRESS_SEED=7 npm run test:stress

import { defineConfig, devices } from '@playwright/test';

/// How long presentations are operated for. Every kind of disturbance comes up
/// at least once however short this is.
export const MINUTES = Number(process.env.CANTARA_STRESS_MINUTES || 1);
if (!(MINUTES > 0)) throw new Error('CANTARA_STRESS_MINUTES has to be a number above 0');

/// Whether the operator presses again without waiting for the program to show
/// the last press. Usually nobody does, and the program loses such presses,
/// which is a defect of its own ("What it found" in the spec) and would end
/// every run before anything else was tried.
export const HASTY = process.env.CANTARA_STRESS_HASTY === '1';

/// Whether the defects the test knows about end the run. Without it they are put
/// right the way a person would, counted, and reported at the end.
export const STRICT = process.env.CANTARA_STRESS_STRICT === '1';

/// Which run it is. Kept in the environment, because Playwright reads this file
/// again in the process that runs the test, and both have to mean the same one.
process.env.CANTARA_STRESS_SEED ||= String(Date.now() % 1000000);
export const SEED = Number(process.env.CANTARA_STRESS_SEED);
if (!Number.isInteger(SEED)) throw new Error('CANTARA_STRESS_SEED has to be a whole number');

export default defineConfig({
  testDir: './tests/stress',
  outputDir: './test-results/stress',
  // The run itself, a round that is under way when the time is up, and the
  // way there and back.
  timeout: MINUTES * 60000 + 300000,
  forbidOnly: !!process.env.CI,
  // Never again: a run that only holds the second time has found something.
  retries: 0,
  workers: 1,
  reporter: process.env.CI ? [['github'], ['list']] : [['list']],
  use: { serviceWorkers: 'block' },
  projects: [{ name: 'chromium', use: { ...devices['Desktop Chrome'] } }],
});
