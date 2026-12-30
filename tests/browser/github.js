// GitHub, as far as the page of another site gets an answer from it.
//
// The archive of a repository is out of such a page's reach, so there is none
// here either: `api.github.com` lists the files, and each of them comes from
// `raw.githubusercontent.com`. That one refuses the question a browser asks
// before it sends headers of the page's own along, which is why a request with
// any of those fails here as well.

import { createHash } from 'node:crypto';

const COMMIT = '4f2ab9c0d1e2f3a4b5c6d7e8f9a0b1c2d3e4f5a6';
const headers = { 'access-control-allow-origin': '*', 'access-control-allow-headers': '*' };

/// What Git names a file's content by.
const hashOf = (content) =>
  createHash('sha1').update(`blob ${Buffer.byteLength(content)}\0`).update(content).digest('hex');

/// Answers for the repositories of `church`. `filesOf` says what the one of a
/// name holds, as an object of contents by path; it is asked every time, so
/// that a test can change it.
///
/// Returns how often a list and how often a file was sent.
export async function answerForRepositories(page, filesOf, network = { online: true }) {
  const sent = { lists: 0, files: 0 };

  await page.route('https://api.github.com/**', (route) => {
    if (!network.online) return route.abort('internetdisconnected');
    const { pathname } = new URL(route.request().url());
    const [, repository] = pathname.match(/^\/repos\/church\/([^/]+)\/git\/trees\/HEAD$/) ?? [];
    // A browser that is sent on to the archive gets nothing to read.
    if (!repository) return route.abort('accessdenied');
    sent.lists += 1;
    const tree = Object.entries(filesOf(repository)).map(([path, content]) => ({
      path,
      mode: '100644',
      type: 'blob',
      sha: hashOf(content),
      size: Buffer.byteLength(content),
    }));
    return route.fulfill({ json: { sha: COMMIT, tree, truncated: false }, headers });
  });

  await page.route('https://raw.githubusercontent.com/church/**', (route) => {
    if (!network.online) return route.abort('internetdisconnected');
    const request = route.request();
    if (request.method() !== 'GET' || request.headers().authorization) {
      return route.abort('accessdenied');
    }
    const [, , repository, commit, ...path] = new URL(request.url()).pathname
      .split('/')
      .map(decodeURIComponent);
    const body = commit === COMMIT ? filesOf(repository)[path.join('/')] : undefined;
    if (body === undefined) return route.fulfill({ status: 404, headers });
    sent.files += 1;
    return route.fulfill({ body, contentType: 'text/plain; charset=utf-8', headers });
  });

  return sent;
}
