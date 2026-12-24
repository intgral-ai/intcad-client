import { readdir, readFile } from 'node:fs/promises';
import { createServer } from 'node:http';
import { createRequire } from 'node:module';
import { scanWorkItemsSurfaces } from './scan.mjs';
import { resolve } from 'node:path';

export async function fixture(test) {
  const { chromium } = createRequire(import.meta.url)(process.env.WORK_ITEMS_PLAYWRIGHT);
  const dist = resolve(process.argv[2]);
  const locales = resolve(dist, '../../../assets/locales');
  const pending = resolve(locales, 'pending');
  const catalogs = await Promise.all((await readdir(pending)).filter(file => /^(work-items-|issue123-assistant).*\.json$/.test(file))
    .map(async file => JSON.parse(await readFile(resolve(pending, file), 'utf8'))));
  const server = createServer(async (request, response) => {
    try {
      const path = request.url === '/' ? 'index.html' : request.url.slice(1);
      const type = { html: 'text/html', js: 'text/javascript', css: 'text/css', ttf: 'font/ttf' }[path.split('.').pop()];
      response.setHeader('Content-Type', type ?? 'application/octet-stream');
      const file = path === 'IBMPlexSans-Variable.ttf' ? resolve(locales, '../fonts/ibm-plex-sans', path) : resolve(dist, path);
      response.end(await readFile(file));
    } catch {
      response.writeHead(404).end();
    }
  });
  await new Promise(done => server.listen(0, '127.0.0.1', done));
  try {
    const browser = await chromium.launch({ executablePath: process.env.CHROMIUM });
    try {
      for (const language of ['en', 'zh']) {
        const base = JSON.parse(await readFile(resolve(locales, `${language}.json`), 'utf8'));
        const strings = Object.fromEntries(Object.entries(Object.assign(base, ...catalogs.map(catalog => catalog[language])))
          .filter(([key]) => key.startsWith('ui.'))
          .map(([key, value]) => [key.slice(3).replace(/_plain$/, '').replace(/_([a-z])/g, (_, letter) => letter.toUpperCase()), value]));
        // The host sends the connections page's words from Mastra's own catalog under connXxx;
        // the fixture names keys from locale names, so name the same words here too.
        for (const [key, value] of Object.entries({ ...strings })) {
          if (key.startsWith('agentChat')) strings[key.slice('agentChat'.length).replace(/^./, letter => letter.toLowerCase())] = value;
        }
        const page = await browser.newPage();
        const crashes = [];
        page.on('pageerror', error => crashes.push(error));
        try {
          await page.addInitScript(() => {
            window.messages = [];
            window.ipc = { postMessage: message => window.messages.push(JSON.parse(message)) };
          });
          await page.goto(`http://127.0.0.1:${server.address().port}`);
          await page.waitForFunction(() => !!window.__assistantHost);
          const initial = {
            view: 'tickets', project: true, dark: false, language, strings,
            workItemsCanComment: true, workItemsContext: '1', ticketActivation: '1',
            workItemsDelegationDesigns: [{ path: 'Box.sc', name: 'Box' }],
            tickets: [], selected: null, record: [], error: null,
          };
          const push = async state => {
            const value = { ...initial, ...state };
            if (state.view === 'assistant') delete value.view;
            await page.evaluate(value => window.__assistantHost.state(value), value);
            await page.evaluate(() => new Promise(resolve => requestAnimationFrame(() => requestAnimationFrame(resolve))));
            if (crashes.length) throw crashes[0];
          };
          await test(page, push, language, strings);
          await scanWorkItemsSurfaces(page, push, language, strings);
        } finally {
          await page.close();
        }
      }
    } finally {
      await browser.close();
    }
  } finally {
    server.close();
  }
}
