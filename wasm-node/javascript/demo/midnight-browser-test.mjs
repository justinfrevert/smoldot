// Smoldot
// Copyright (C) 2019-2026  Parity Technologies (UK) Ltd.
// SPDX-License-Identifier: GPL-3.0-or-later WITH Classpath-exception-2.0

// Headless browser harness for `midnight-browser.html`. Boots a static
// HTTP server in-process, opens Chromium via Playwright, points it at
// the demo, and reports console output. Exits when it has observed at
// least one finalized head + one new head, or after a timeout.

import { createServer } from 'node:http';
import * as fs from 'node:fs/promises';
import * as path from 'node:path';
import process from 'node:process';
import { chromium } from 'playwright';

// Serve from the smoldot2 repo root so both /wasm-node/javascript/dist/...
// and /demo-chain-specs/... resolve via the same origin.
const ROOT = path.resolve(import.meta.dirname, '../../..');
const PORT = 8765;
const TIMEOUT_MS = 60_000;

// Minimal static server for the wasm-node/javascript directory.
const mime = {
    '.html': 'text/html',
    '.mjs': 'application/javascript',
    '.js': 'application/javascript',
    '.json': 'application/json',
    '.ts': 'application/javascript',
    '.css': 'text/css',
};
const server = createServer(async (req, res) => {
    try {
        const url = new URL(req.url, `http://${req.headers.host}`);
        let p = path.join(ROOT, decodeURIComponent(url.pathname));
        const stat = await fs.stat(p).catch(() => null);
        if (stat && stat.isDirectory()) p = path.join(p, 'index.html');
        if (!p.startsWith(ROOT)) {
            res.writeHead(403); res.end(); return;
        }
        const body = await fs.readFile(p);
        res.writeHead(200, { 'Content-Type': mime[path.extname(p)] || 'application/octet-stream' });
        res.end(body);
    } catch (err) {
        res.writeHead(404); res.end(String(err.message));
    }
});

await new Promise((resolve) => server.listen(PORT, '127.0.0.1', resolve));
console.log(`(test) static server on http://127.0.0.1:${PORT}`);

const browser = await chromium.launch({ headless: true });
const context = await browser.newContext();
const page = await context.newPage();

let finalizedSeen = 0;
let newHeadsSeen = 0;
let firstError = null;

page.on('console', (msg) => {
    const text = msg.text();
    console.log(`(browser:${msg.type()}) ${text}`);
    if (text.includes('finalized #')) finalizedSeen += 1;
    if (text.includes('new       #')) newHeadsSeen += 1;
});
page.on('pageerror', (err) => {
    console.error(`(browser pageerror) ${err.message}`);
    if (!firstError) firstError = err;
});

const url = `http://127.0.0.1:${PORT}/wasm-node/javascript/demo/midnight-browser.html?spec=/demo-chain-specs/midnight-dev.json`;
console.log(`(test) navigating to ${url}`);
await page.goto(url, { waitUntil: 'domcontentloaded' });

// Wait for sustained progress (1+ finalized AND 1+ new) or timeout.
const deadline = Date.now() + TIMEOUT_MS;
while (Date.now() < deadline) {
    if (finalizedSeen >= 1 && newHeadsSeen >= 1) break;
    if (firstError) break;
    await new Promise((r) => setTimeout(r, 1000));
}

console.log(`(test) result: finalized=${finalizedSeen} new=${newHeadsSeen} firstError=${firstError?.message ?? 'none'}`);
await browser.close();
server.close();
process.exit(finalizedSeen >= 1 && newHeadsSeen >= 1 ? 0 : 1);
