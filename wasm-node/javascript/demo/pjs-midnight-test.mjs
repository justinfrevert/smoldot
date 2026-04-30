// Headless verification that PJS Apps boots, picks up the Midnight Light
// Client provider, hands off to our forked smoldot, and starts pulling
// chain state from the local-env over /ws. Watches browser console for
// smoldot's "finalized" output — same proof-of-life used by the standalone
// midnight-browser-test smoke check, just running through the full PJS
// Apps stack instead of a hand-rolled HTML harness.

import { chromium } from 'playwright';

const PJS_URL = 'http://127.0.0.1:3000/?rpc=light://substrate-connect/midnight';
const TIMEOUT_MS = 180_000;

const browser = await chromium.launch({ headless: true });
const page = await browser.newPage();

let smoldotChainInit = false;
let finalized = 0;
let newHeads = 0;
let firstError = null;

page.on('console', (msg) => {
    const t = msg.text();
    // Only pull out smoldot lines + errors to avoid PJS Apps' own console firehose.
    if (msg.type() === 'error') console.log('(browser:err)', t);
    if (t.includes('Smoldot v')) console.log('(smoldot)', t);
    if (t.includes('Chain initialization complete')) { smoldotChainInit = true; console.log('(smoldot)', t); }
    if (t.includes('Finalized block runtime')) { finalized++; console.log('(smoldot)', t); }
    if (/GrandPa.*warp.*sync|warp.*sync.*finished|warp.*sync.*started/i.test(t)) console.log('(smoldot)', t);
    // PJS Apps subscribes to new heads via the api; smoldot's [json-rpc-*]
    // logs are noisy. Count any "Best block" / "Finalized block" mentions.
    if (/Best block #|Finalized block #/.test(t)) newHeads++;
});
page.on('pageerror', (e) => { console.error('(pageerror)', e.message); if (!firstError) firstError = e; });

console.log('(test) navigating', PJS_URL);
await page.goto(PJS_URL, { waitUntil: 'domcontentloaded', timeout: 90_000 });

const deadline = Date.now() + TIMEOUT_MS;
while (Date.now() < deadline) {
    if (smoldotChainInit && finalized >= 1) break;
    if (firstError) break;
    await new Promise((r) => setTimeout(r, 1000));
}

console.log(`(test) result: chainInit=${smoldotChainInit} finalized=${finalized} newHeads=${newHeads} pageErr=${firstError?.message ?? 'none'}`);
await browser.close();
process.exit(smoldotChainInit && finalized >= 1 ? 0 : 1);
