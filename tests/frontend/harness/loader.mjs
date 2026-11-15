// ESM resolve hook for frontend tests: maps browser-absolute imports ("/static/js/x.js")
// to files on disk, so real modules (with nested imports) run unchanged in Node.
import { pathToFileURL, fileURLToPath } from 'node:url';
import path from 'node:path';

const staticRoot = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '../../../src/print_pilot/static');

export async function resolve(specifier, context, nextResolve) {
  if (specifier.startsWith('/static/')) {
    const [file, query = ''] = specifier.slice('/static/'.length).split('?');
    const url = pathToFileURL(path.join(staticRoot, file)).href + (query ? `?${query}` : '');
    return nextResolve(url, context);
  }
  return nextResolve(specifier, context);
}
