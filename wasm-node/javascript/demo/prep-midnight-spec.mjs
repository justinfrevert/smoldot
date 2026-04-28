// Smoldot
// Copyright (C) 2019-2026  Parity Technologies (UK) Ltd.
// SPDX-License-Identifier: GPL-3.0-or-later WITH Classpath-exception-2.0

// Prepares a Midnight chain spec for use with smoldot by:
//  1. fetching the SCALE-encoded genesis `Header` from a running Midnight
//     node and writing it as the top-level `genesisHeader` field, and
//  2. populating `bootNodes` with the running node's libp2p listen
//     addresses.
//
// Without `genesisHeader`, smoldot's default reconstruction
// (`{state_root, empty_digest}`) computes the wrong genesis hash for
// Midnight (whose genesis carries a non-empty extrinsics root + one
// `MNSV` consensus digest item), which then poisons every libp2p
// substream negotiation with `ProtocolNotAvailable`.
//
// Usage:
//   node demo/prep-midnight-spec.mjs <input-spec.json> <output-spec.json> [<rpc-url>]
//
// `<rpc-url>` defaults to `ws://127.0.0.1:9944` (the dev node from
// reference_mn2_dev_startup).

import * as fs from 'node:fs';
import { WebSocket } from 'ws';
import process from 'node:process';

const inputPath = process.argv[2];
const outputPath = process.argv[3];
const rpcUrl = process.argv[4] || 'ws://127.0.0.1:9944';
if (!inputPath || !outputPath) {
    console.error('usage: node demo/prep-midnight-spec.mjs <input-spec.json> <output-spec.json> [<rpc-url>]');
    process.exit(2);
}

const ws = new WebSocket(rpcUrl);
const pending = new Map();
let nextId = 1;
function rpc(method, params = []) {
    const id = nextId++;
    return new Promise((resolve, reject) => {
        pending.set(id, { resolve, reject });
        ws.send(JSON.stringify({ jsonrpc: '2.0', id, method, params }));
    });
}
ws.on('message', (data) => {
    const msg = JSON.parse(data.toString('utf8'));
    const handler = pending.get(msg.id);
    if (!handler) return;
    pending.delete(msg.id);
    if (msg.error) handler.reject(new Error(msg.error.message || JSON.stringify(msg.error)));
    else handler.resolve(msg.result);
});
ws.on('error', (err) => { console.error('rpc websocket error:', err.message); process.exit(1); });

await new Promise((resolve, reject) => {
    ws.once('open', resolve);
    ws.once('error', reject);
});

// Header SCALE = parent_hash[32] || compact(number) || state_root[32] ||
// extrinsics_root[32] || compact(len(logs)) || logs[i] (each log is a
// hex blob from the RPC, already SCALE-encoded with its variant byte).
function hex(v) { return v.startsWith('0x') ? v.slice(2) : v; }
function hexBytes(v) { return Buffer.from(hex(v), 'hex'); }
function compact(n) {
    // Substrate compact-int encoding (covers small block numbers).
    const v = BigInt(n);
    if (v < 1n << 6n) return Buffer.from([Number(v) << 2]);
    if (v < 1n << 14n) {
        const x = (Number(v) << 2) | 0b01;
        return Buffer.from([x & 0xff, (x >> 8) & 0xff]);
    }
    if (v < 1n << 30n) {
        const x = (Number(v) << 2) | 0b10;
        return Buffer.from([x & 0xff, (x >> 8) & 0xff, (x >> 16) & 0xff, (x >>> 24) & 0xff]);
    }
    throw new Error('compact: big-int branch not needed for genesis (n=0)');
}
function encodeHeader(h) {
    const parentHash = hexBytes(h.parentHash);
    const number = compact(typeof h.number === 'string' ? parseInt(h.number, 16) : h.number);
    const stateRoot = hexBytes(h.stateRoot);
    const extrinsicsRoot = hexBytes(h.extrinsicsRoot);
    const logs = (h.digest?.logs || []).map(hexBytes);
    const logsLen = compact(logs.length);
    return Buffer.concat([parentHash, number, stateRoot, extrinsicsRoot, logsLen, ...logs]);
}

console.log('connecting to', rpcUrl);
const genesisHash = await rpc('chain_getBlockHash', [0]);
const header = await rpc('chain_getHeader', [genesisHash]);
const headerHex = '0x' + encodeHeader(header).toString('hex');
console.log('genesis hash       :', genesisHash);
console.log('genesisHeader bytes:', headerHex.length / 2 - 1, 'bytes');

const listenAddrs = await rpc('system_localListenAddresses', []);
const wsAddrs = listenAddrs.filter(a => a.includes('/ws') || a.includes('/wss'));
console.log('listen addrs       :', listenAddrs.length, 'total,', wsAddrs.length, 'WS-capable');
if (wsAddrs.length === 0) {
    console.warn(
        '\n  WARNING: the node has no /ws or /wss multiaddr.\n' +
        '  TCP-only bootnodes work for this Node.js demo (smoldot is running\n' +
        '  in Node, where TCP is allowed) but a real browser smoldot client\n' +
        '  cannot use them. To enable WS, restart mn2 with e.g.\n' +
        '    --listen-addr /ip4/0.0.0.0/tcp/30334/ws\n'
    );
}
const peerId = listenAddrs[0]?.match(/\/p2p\/([^/]+)/)?.[1];
const bootNodes = listenAddrs.length > 0 ? listenAddrs : (peerId
    ? [`/ip4/127.0.0.1/tcp/30333/p2p/${peerId}`]
    : []);

const spec = JSON.parse(fs.readFileSync(inputPath, 'utf8'));
spec.genesisHeader = headerHex;
spec.bootNodes = bootNodes;
fs.writeFileSync(outputPath, JSON.stringify(spec, null, 2));
console.log('wrote', outputPath);
ws.close();
