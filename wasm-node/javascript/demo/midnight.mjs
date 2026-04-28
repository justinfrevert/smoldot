// Smoldot
// Copyright (C) 2019-2026  Parity Technologies (UK) Ltd.
// SPDX-License-Identifier: GPL-3.0-or-later WITH Classpath-exception-2.0

// Smoke-test demo for the `midnight` feature. Boots smoldot-light in
// Node.js against a Midnight chain spec, prints chain progress, and
// exposes a JSON-RPC bridge on port 9944 so polkadot-js Apps (or any
// standard Substrate tooling) can connect.
//
// Prerequisites:
//   1. A running Midnight node — for local dev:
//        docker run -d --name midnight-node-dev \
//          -p 9944:9944 -p 30333:30333 \
//          -e CFG_PRESET=dev \
//          -e SIDECHAIN_BLOCK_BENEFICIARY=04bcf7ad3be7a5c790460be82a713af570f22e0f801f6659ab8e84a52be6969e \
//          ghcr.io/midnight-ntwrk/midnight-node:latest-arm64
//   2. A Midnight chain spec post-processed to include `genesisHeader`
//      and bootNodes — generate with:
//        docker exec midnight-node-dev /midnight-node build-spec --chain="" --raw \
//          > /tmp/midnight-dev-raw.json
//        node demo/prep-midnight-spec.mjs \
//          /tmp/midnight-dev-raw.json \
//          ../../demo-chain-specs/midnight-dev.json
//
// Then build smoldot with the `midnight` feature and run the demo:
//   npm run build:midnight
//   node demo/midnight.mjs ../../demo-chain-specs/midnight-dev.json
//
// You can then point polkadot-js Apps at:
//   https://polkadot.js.org/apps/?rpc=ws://127.0.0.1:9944

import * as smoldot from '../dist/mjs/index-nodejs.js';
import { WebSocketServer } from 'ws';
import process from 'node:process';
import * as fs from 'node:fs';

const specPath = process.argv[2] || '../../demo-chain-specs/midnight-dev.json';
const chainSpec = fs.readFileSync(specPath, 'utf8');
const decoded = JSON.parse(chainSpec);
if (!decoded.genesisHeader) {
    console.error(
        'ERROR: chain spec is missing the `genesisHeader` field.\n' +
        '       Generate one with `node demo/prep-midnight-spec.mjs` against a\n' +
        '       running Midnight node — see the banner of this file.'
    );
    process.exit(2);
}
if (!Array.isArray(decoded.bootNodes) || decoded.bootNodes.length === 0) {
    console.warn('WARNING: chain spec has no bootNodes — smoldot will have no peers to dial.');
}

const client = smoldot.start({
    maxLogLevel: process.stdout.isTTY ? 3 : 4,
    forbidTcp: false,
    forbidWs: false,
    forbidNonLocalWs: false,
    forbidWss: false,
    cpuRateLimit: 0.5,
    logCallback: (_level, target, message) => {
        const t = new Date().toISOString().slice(11, 23);
        console.log(`[${t}] [${target}] ${message}`);
    },
});

console.log(`(midnight-demo) starting smoldot for "${decoded.name}" (id=${decoded.id})`);
const chain = await client.addChain({ chainSpec });

// Smoke-test ids start at a high range so they can't collide with PJS-
// Apps' ids (which start at 1). The single response loop below routes
// these by id back to internal handlers, and forwards everything else
// — including their responses, since PJS will just ignore unknown ids
// — to every connected WS client.
const SMOKE_ID_BASE = 1_000_000;
let nextSmokeId = SMOKE_ID_BASE;
const pendingSmoke = new Map();
const smokeSubs = new Map();

function smokeRpc(method, params = []) {
    const id = nextSmokeId++;
    return new Promise((resolve, reject) => {
        pendingSmoke.set(id, { resolve, reject });
        chain.sendJsonRpc(JSON.stringify({ jsonrpc: '2.0', id, method, params }));
    });
}
function smokeSubscribe(method, params, onNotification) {
    return smokeRpc(method, params).then((subId) => {
        smokeSubs.set(subId, onNotification);
        return subId;
    });
}

const wsClients = new Set();

// Single consumer of smoldot's response stream. Forwards every message
// to every WS client, and additionally taps into smoke-test ids/subs.
(async () => {
    for (;;) {
        let raw;
        try { raw = await chain.nextJsonRpcResponse(); } catch { return; }
        for (const c of wsClients) {
            try { c.send(raw); } catch {}
        }
        let msg;
        try { msg = JSON.parse(raw); } catch { continue; }
        if (msg.id !== undefined && pendingSmoke.has(msg.id)) {
            const { resolve, reject } = pendingSmoke.get(msg.id);
            pendingSmoke.delete(msg.id);
            if (msg.error) reject(new Error(msg.error.message || JSON.stringify(msg.error)));
            else resolve(msg.result);
            continue;
        }
        const subId = msg?.params?.subscription;
        if (subId !== undefined && smokeSubs.has(subId)) {
            smokeSubs.get(subId)(msg.params.result);
        }
    }
})();

(async () => {
    try {
        const health = await smokeRpc('system_health');
        console.log('(midnight-demo) system_health:', health);
        const chainName = await smokeRpc('system_chain');
        console.log('(midnight-demo) system_chain :', chainName);
        await smokeSubscribe('chain_subscribeFinalizedHeads', [], (head) => {
            const num = parseInt(head.number, 16);
            console.log(`(midnight-demo) finalized #${num} parent=${head.parentHash.slice(0, 14)}…`);
        });
        await smokeSubscribe('chain_subscribeNewHeads', [], (head) => {
            const num = parseInt(head.number, 16);
            console.log(`(midnight-demo) new      #${num} extrinsicsRoot=${head.extrinsicsRoot.slice(0, 14)}…`);
        });
    } catch (err) {
        console.error('(midnight-demo) smoke-test error:', err.message);
    }
})();

// JSON-RPC WebSocket bridge for PJS-Apps and similar tooling.
const bridgePort = parseInt(process.env.SMOLDOT_BRIDGE_PORT || '9944', 10);
const wsServer = new WebSocketServer({ port: bridgePort });
wsServer.on('connection', (connection, request) => {
    console.log(`(midnight-demo) WS client connected: ${request.socket.remoteAddress}`);
    wsClients.add(connection);
    connection.on('message', (data, isBinary) => {
        if (isBinary) { connection.close(1002); return; }
        chain.sendJsonRpc(data.toString('utf8'));
    });
    connection.on('close', () => {
        wsClients.delete(connection);
        console.log(`(midnight-demo) WS client disconnected: ${request.socket.remoteAddress}`);
    });
});

console.log('(midnight-demo) smoke test running; logs above show chain progress.');
console.log(`(midnight-demo) JSON-RPC bridge listening on ws://127.0.0.1:${bridgePort}`);
console.log(`(midnight-demo) PJS-Apps URL: https://polkadot.js.org/apps/?rpc=ws://127.0.0.1:${bridgePort}`);

process.on('SIGINT', async () => {
    try { await chain.remove(); await client.terminate(); } catch {}
    process.exit(0);
});
