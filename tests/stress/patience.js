// Waiting, for everything in this folder.

export const sleep = (ms) => new Promise((done) => setTimeout(done, ms));

/// Asks `question` again and again until its answer is truthy, and gives that
/// back. `what` is what the run fails with if that takes longer than `limit`.
export async function until(what, question, limit = 15000) {
  const asked = Date.now();
  let last;
  while (Date.now() - asked < limit) {
    try {
      const answer = await question();
      if (answer) return answer;
      last = undefined;
    } catch (error) {
      last = error;
    }
    await sleep(100);
  }
  throw new Error(`${what} (waited ${limit} ms)${last ? `: ${last.message}` : ''}`);
}
