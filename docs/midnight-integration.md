# Smoldot as an alternative Midnight client — integration spec

Status: Design draft, exploratory branch. Author: initial research session, 2026-04-23.
Prerequisite reading: this file. Self-contained; no other docs required.

## 1. Purpose

This document specifies how to extend smoldot to be a **full, self-verifying client for the Midnight Substrate chain** (`github.com/midnightntwrk/mn4`), including block body execution against Midnight's off-trie ledger. It is intended to be picked up by an engineer who was not part of the original exploratory session.

The exploratory session established that:

- Midnight's block/header format, AURA consensus, and GRANDPA finality are **stock Substrate**. Smoldot's sync paths work after three small patches (see §3.1).
- The divergence that matters for full-node semantics is in the **runtime WASM**: it imports ~22 non-standard host functions in the `ext_ledger_8_bridge_*_version_1` namespace, backed by Midnight's off-trie ledger (a ParityDB-backed store managed by the `midnight-ledger` crate family).
- Body execution fails today because (a) those host functions are unresolved in smoldot, and (b) at least one custom inherent (`ntobsrve`) relies on Cardano data smoldot cannot fabricate.

The goal is to land the integration properly: smoldot **runs `Core_execute_block` and `BlockBuilder_check_inherents` for Midnight blocks**, mutates a persistent Midnight ledger, and exposes Midnight's RPC surface (`midnight_getContractState`, `midnight_getLedgerStateRoot`, etc.) — all **without adding Substrate client/runtime crates** (`sp-*`, `sc-*`, `frame-*`) to smoldot's dependency graph.

## 2. Constraints that shape the design

Two hard constraints steer the architecture. They are stated up front so reviewers can verify every subsequent choice respects them:

1. **No Substrate deps in smoldot.** Smoldot deliberately avoids `sp-io`, `sp-runtime-interface`, `sp-externalities`, `sp-runtime`, `frame-*`, `sc-*`. Any design that pulls those in for the sake of reuse is rejected.
2. **No embedded Substrate native-executor.** Delegating to `sc-executor` would drag in the Substrate client stack and duplicate smoldot's own VM. Rejected.

These constraints eliminate two otherwise-tempting paths (a separate `sc-executor`-based integration, and a naive link of `midnight-node-ledger` which re-exports `sp-runtime-interface`). What remains is a single architecture, specified in §4.

## 3. Scope

**In scope**

- Implement all 22 `ext_ledger_8_bridge_*_version_1` host functions natively inside smoldot's VM state machine.
- Link the **Midnight ledger crates directly** (`midnight-ledger`, `midnight-zswap`, `midnight-transient-crypto`, `midnight-onchain-runtime`, `midnight-serialize`, `midnight-storage-core`, `midnight-storage`, `midnight-coin-structure`, `midnight-base-crypto`) — **not** `midnight-node-ledger`, which exists only to expose them through Substrate's `#[runtime_interface]` macro.
- Maintain a parallel Midnight ledger database (ParityDB) alongside smoldot's sqlite block store, keyed by the ledger's own state root.
- Feed `BlockContext` (timestamp, parent hash, block-time drift) into the ledger for each block execution.
- Support Midnight's custom inherents (`ntobsrve` and any others the runtime requires), implemented as smoldot-native inherent providers.
- Implement Midnight-specific JSON-RPC methods on smoldot's RPC surface.

**Out of scope**

- **wasm-node / browser target.** `midnight-ledger` brings in native-only dependencies (ParityDB, ZK proving, large native crypto). A browser version is a separate project.
- **Block production.** Smoldot is a reader.
- **Partner-chains validator selection from Cardano (Minotaur).** Treat the validator set as coming from GRANDPA authority-change digest items (standard smoldot mechanism) and defer independent Cardano verification.
- **Ledger version 7 migrations.** Assume only `ledger_8`. Midnight ran its 7→8 migration in production; a new client today only needs to speak v8.

### 3.1 Patches already in tree

- `full-node/src/consensus_service.rs` — `allow_unresolved_imports: true` (two sites).
- `full-node/src/consensus_service.rs` — `allow_unknown_consensus_engines: true` in `AllSync::Config`.
- `lib/src/chain_spec/structs.rs` + `lib/src/chain_spec.rs` — added optional `genesisHeader: HexString` top-level chain-spec field.

These enable Tier-1 sync (peering, warp sync, header verification) but not body execution.

### 3.2 Known remaining blockers for Tier-1 sync (to resolve in Phase 0)

- Peer-ban race: `consensus_service.rs:2914-2948` bans peers on `GrandpaCommitError` / `JustificationError`, including the transient "target block isn't in the chain" case that fires during warp sync.
- `download_bodies: false` mode has two panic sites (`consensus_service.rs:2713`, the warp-sync-finished body-less arm). Optional — this spec intends to download bodies.

## 4. Architecture

A single architecture: **native host functions inside smoldot's VM, backed by direct links to the Midnight ledger crates**.

```
┌─────────────────────── smoldot-full-node (single binary) ─────────────────────────┐
│                                                                                    │
│  libp2p / sync / chain_information  (unchanged)                                    │
│               │                                                                    │
│               ▼                                                                    │
│  executor::host::HostVmPrototype  ◄──── Midnight runtime WASM                      │
│               │                                                                    │
│               │  on host-function call:                                            │
│               │    • existing ext_* (storage, crypto, hashing, trie): as today     │
│               │    • new ext_ledger_8_bridge_*_version_1: dispatch to MidnightHost │
│               ▼                                                                    │
│         MidnightHost { ledger_db: parity_db::Db, current_state_key: Vec<u8>,       │
│                        block_context: BlockContext }                               │
│               │                                                                    │
│               │  each bridge fn reads/writes the ledger_db via:                    │
│               ▼                                                                    │
│         midnight-ledger, midnight-zswap, midnight-transient-crypto, …              │
│         (upstream Midnight crates; NO sp-* / frame-* / sc-*)                       │
│                                                                                    │
│  full_sqlite block/state database  (unchanged)                                     │
└────────────────────────────────────────────────────────────────────────────────────┘
```

Key property: the **only** new dependencies smoldot pulls in are the `midnight-*` crates (and their transitive deps, like `parity-db`, which is not a `sp-*` crate). No Substrate runtime or client crates enter smoldot's graph.

### 4.1 Why this decision

Alternatives considered and rejected:

- **Link `midnight-node-ledger` directly.** It's the crate that already registers the 22 host functions via `#[runtime_interface]`. Tempting: zero new code in smoldot for the bridge layer. Rejected: it depends on `sp-runtime-interface`, `sp-externalities`, `sp-runtime`, `frame-support`. Using it re-imports the Substrate dep wall the constraints forbid.
- **Shelled-out executor service.** Put `midnight-node-ledger` in a separate binary and have smoldot call it over a unix socket. Keeps sp-* out of smoldot. Rejected: produces a throwaway layer that exists only to bridge the dep constraint; adds operational complexity; loses the "single binary" property smoldot is valued for. If the integration is worth doing, it's worth doing in-tree.
- **Embed `sc-executor`.** Rejected up front per constraint §2.

What the chosen path requires: **reimplementing the 22 bridge functions natively in smoldot.** Each one is ~5–20 lines of argument deserialization + direct call into the `midnight-ledger` family + result encoding. The bridge layer in the upstream `midnight-node-ledger` crate's `host_api::ledger_8` module is the canonical reference for what each function does.

### 4.2 Dependency inventory

New crates added to `full-node/Cargo.toml`. All from `github.com/midnightntwrk/midnight-ledger` with pinned tags (same versions the upstream Midnight node uses today):

- `midnight-ledger` (tag `crate-ledger-8.1.0-rc.1`), with feature `proving`
- `midnight-zswap` (tag `zswap-8.1.0-rc.1`)
- `midnight-transient-crypto` (tag `transient-crypto-2.1.0-rc.1`)
- `midnight-onchain-runtime` (tag `onchain-runtime-3.1.0-rc.1`)
- `midnight-serialize` (tag `serialize-1.1.0-rc.1`)
- `midnight-storage-core` (tag `storage-core-1.2.0-rc.2`)
- `midnight-storage` (version `=2.0.1` from crates.io, feature `parity-db`)
- `midnight-coin-structure` (version `^2.0.0` from crates.io)
- `midnight-base-crypto` (version `^1.0.0` from crates.io)

Transitively: `parity-db`, ZK proving libraries, native crypto. All native-only; no `sp-*` / `sc-*` / `frame-*` in the tree after these are added.

Verification step before starting Phase 2: `cargo tree --package smoldot-full-node | grep -E '^(sp-|sc-|frame-)'` should return no lines.

### 4.3 What stays in `lib/` vs what lives in `full-node/`

- The 22 new `HostFunction` enum variants and their dispatch-match arms live in `lib/src/executor/host.rs` (+ `lib/src/executor/host/functions.rs` macro). This keeps the VM self-contained.
- **BUT**: the implementation of each arm calls into `midnight-ledger`. Those crates are heavy (native-only, large), so `lib/` gaining them as unconditional deps would regress smoldot's mission.

Resolution: **feature-gate**. Add `midnight` as a new opt-in Cargo feature on `smoldot` (in `lib/`). When disabled (the default), the new enum variants are omitted and smoldot is byte-identical to today. When enabled, the variants and dispatch arms are compiled in, and the `midnight-*` crates are linked. `full-node/Cargo.toml` enables the feature; `wasm-node/Cargo.toml` does not and cannot.

This way smoldot's `lib/` gets the code but consumers who don't want it pay nothing.

## 5. Phased implementation plan

Estimates assume a single engineer familiar with smoldot and comfortable reading Midnight's runtime/ledger code. Adjust accordingly.

### Phase 0 — Unblock sync (1–2 days)

Goal: smoldot sustains a connection to a Midnight node indefinitely, imports headers past warp sync, reports the canonical best/finalized head.

- **0.1** Fix the GRANDPA finality-proof race at `full-node/src/consensus_service.rs:2914-2948`. For `JustificationError` variants indicating "block not yet in chain," buffer the justification and re-verify after warp sync completes, instead of banning the peer. Don't touch genuinely-malicious cases.

**Exit criteria.** `smoldot full-node run` against a Midnight dev node for 30 minutes without peer-ban. Smoldot's reported finalized head matches the upstream node's via its own verification path.

### Phase 1 — Scaffolding for Midnight host functions (2–3 days, no new deps)

Goal: smoldot instantiates the Midnight runtime with full recognition of the bridge functions, but every call returns a recognizable stub. Enables end-to-end reach of `Core_execute_block` before implementing actual semantics.

- **1.1** Add the `midnight` feature to `lib/Cargo.toml`, default off.
- **1.2** Under `#[cfg(feature = "midnight")]`, extend the `host_functions!` macro invocation in `lib/src/executor/host/functions.rs` with the 22 variants (names copied verbatim from the upstream `midnight-node-ledger` crate's `host_api::ledger_8` module).
- **1.3** Add a `MidnightHostCtx` struct in a new module `lib/src/executor/host/midnight.rs`. Initially: empty except for `current_state_key: Vec<u8>`. Plumb it through `HostVmPrototype::new`'s `Config` as an optional field.
- **1.4** Extend `host.rs`'s dispatch match with 22 new arms, each calling `midnight::stub_<fn_name>(ctx, &args)` that `log::warn!`s and returns a benign default (empty `Vec<u8>`, `Ok(())`, zero, etc.). Encode returns via smoldot's existing allocator helpers so the runtime sees well-formed data.
- **1.5** In `full-node/Cargo.toml`, enable the `midnight` feature on the `smoldot` dep.

**Exit criteria.** `smoldot-full-node --chain midnight-spec.json` instantiates the runtime, runs `AuraApi_slot_duration` (which doesn't hit the stubs), reaches warp sync completion, and when body execution first fires logs 22-function-name warnings. No panics; `execute_block` fails at a later runtime check (expected — stubs aren't semantically correct) but the dispatch machinery works end-to-end.

### Phase 2 — Read-only bridge functions (~1 week)

Goal: the 10 bridge functions that don't mutate ledger state return real data. These are the lowest-risk to implement because there's no DB write path.

- **2.1** Add Midnight deps listed in §4.2 under the `midnight` feature. Run `cargo tree | grep -E '^(sp-|sc-|frame-)'`; expected empty.
- **2.2** Expand `MidnightHostCtx` to own a `parity_db::Db` handle pointing at the ledger DB directory.
- **2.3** Implement arms, in this order (simplest first — each unblocks the next):
  1. `get_version` — constant or `midnight_ledger::VERSION`.
  2. `get_ledger_state_root` — look up state by current key, return root bytes.
  3. `get_zswap_state_root` — same, from the zswap sub-tree.
  4. `get_ledger_parameters` — serialize the on-chain `LedgerParameters`.
  5. `get_contract_state` — by contract address.
  6. `get_zswap_chain_state` — by contract address.
  7. `get_unclaimed_amount` — lookup by beneficiary.
  8. `get_transaction_cost` — decode tx, compute `GasCost`.
  9. `get_decoded_transaction` — deserialize bytes into `Tx` via `midnight-serialize`.
  10. `is_governance_allowed_system_tx` — whitelist check.

Each arm pattern: read VM memory for args, call into `midnight-ledger`, SCALE-encode (via `parity-scale-codec` — already a smoldot dep) the result, write back to VM memory.

**Exit criteria.** With Phase 4 not yet done, custom RPC methods (§5.5 Phase 5) that only require reads return correct results against the dev chain.

### Phase 3 — Ledger DB lifecycle (~3–5 days)

Goal: smoldot owns a persistent ParityDB ledger store that survives restarts.

- **3.1** Implement `set_default_storage`, `flush_storage`, `ensure_storage_initialized`. These are the lifecycle functions; they manage the global `ledger_storage` handle that mutating functions use. Study the upstream `midnight-node-ledger` crate's `versions/common/mod.rs` and `versions/common/storage.rs` for the exact semantics.
- **3.2** Configure the DB path via the full-node CLI (new flag `--midnight-ledger-db-path`, default `<datadir>/midnight-ledger`).
- **3.3** On startup, smoldot must guarantee the ledger DB's current state root matches the state referenced by the chain's current finalized block. If mismatched (e.g., ledger DB was pruned or lost), reinitialize from genesis and replay. Replay uses the already-implemented Phase 4 mutating functions.

**Exit criteria.** Restarting smoldot mid-sync resumes without re-downloading the whole chain or re-initializing the ledger from zero.

### Phase 4 — Mutating bridge functions (~1.5–2 weeks)

Goal: `Core_execute_block` completes for Midnight blocks; ledger state advances correctly.

- **4.1** Implement `validate_transaction`, `validate_guaranteed_execution` — pure validation, no DB writes but full ZK/signature checks.
- **4.2** Implement `apply_transaction` — the hot path. Deserialize, verify, apply, update `current_state_key`, return `TransactionAppliedStateRoot`.
- **4.3** Implement `apply_system_transaction` — same for system txs.
- **4.4** Implement `post_block_update` — end-of-block hook. Must run after all `apply_*` calls for the block.
- **4.5** Implement the `construct_*` helpers (`construct_cnight_generates_dust_event`, `construct_cnight_generates_dust_system_tx`, `construct_distribute_night_cardano_bridge_system_tx`, `construct_distribute_reserve_system_tx`, `construct_distribute_treasury_system_tx`). These are deterministic constructors used by the runtime; no DB access.

**Exit criteria.** Smoldot + a running Midnight dev node: for 500 consecutive blocks, smoldot's computed `ledger_state_root` after executing each block equals the upstream node's (obtainable via `midnight_getLedgerStateRoot` RPC on the upstream node).

### Phase 5 — Custom inherents (~3–5 days)

Goal: `BlockBuilder_check_inherents` passes for every Midnight block.

- **5.1** Identify every custom inherent the runtime requires. `ntobsrve` (native-token observation) is the known one; inspect the upstream Midnight runtime crate and primitives crates for others.
- **5.2** For each, implement a smoldot-native inherent provider. In dev mode: replay the fixed values the upstream node uses (derivable from its dev-mode resource configs). For non-dev chains, this either requires a Cardano follower (out of scope) or a "trust the block's inherent data" mode.

**Exit criteria.** 500 consecutive blocks from the dev chain pass `check_inherents` without warnings.

### Phase 6 — Midnight RPC passthrough (3–5 days)

Goal: third-party wallets pointing at smoldot's RPC endpoint see the same answers as the upstream Midnight node's endpoint.

- **6.1** Extend `full-node/src/json_rpc_service.rs` to recognize the Midnight-specific methods: `midnight_getContractState`, `midnight_getDecodedTransaction`, `midnight_getLedgerStateRoot`, `midnight_getNetworkId`, `midnight_getUnclaimedAmount`, `midnight_getZswapChainState`, `midnight_getLedgerParameters`, `midnight_getTransactionCost`, `midnight_getLedgerVersion`.
- **6.2** Each method issues a runtime call to `MidnightRuntimeApi_*` on the current best block via `runtime_call::run`. The runtime itself will call the Phase 2 host functions.

**Exit criteria.** Against the dev chain, `curl` of each `midnight_*` method against smoldot returns byte-identical JSON to the same call against the upstream Midnight node.

## 6. Critical file:line references for pick-up

Pre-existing smoldot code the integration touches:

- `lib/src/executor/host.rs:311` — `HostVmPrototype::new`. The `Config` struct grows one new field (Phase 1.3).
- `lib/src/executor/host.rs:1032-3000+` — dispatch match; 22 new arms get added here (Phase 1.4, fleshed out in Phases 2 and 4).
- `lib/src/executor/host/functions.rs:23-55` — `host_functions!` macro. The macro invocation at line 57 gains 22 entries under `#[cfg(feature = "midnight")]`.
- `full-node/src/consensus_service.rs:2705-2718` — `execute_block_and_insert` invocation. Unchanged — the runtime now successfully executes because the host fns resolve.
- `full-node/src/consensus_service.rs:2914-2948` — finality-proof error handler; Phase 0.1.
- `full-node/src/json_rpc_service.rs` — JSON-RPC dispatch; Phase 6.

Midnight side — canonical references when implementing each arm. All paths below are inside the upstream Midnight node repository (`github.com/midnightntwrk/midnight-node`):

- `ledger/src/host_api/ledger_8.rs` (the upstream `midnight-node-ledger` crate) — **the** source of truth for the 22 function signatures. Every smoldot arm must mirror the argument/return types defined here (modulo the `#[runtime_interface]` wrapper).
- `ledger/src/versions/common/mod.rs` (around line 158) — `Bridge<S, D>` struct. Each host function method in `ledger_8.rs` delegates to a method on `Bridge`; those methods are the canonical implementation to reimplement.
- `ledger/src/versions/common/storage.rs` — ledger storage lifecycle (`set_default_storage`, `try_get_default_storage`, `flush_storage`). Reference for Phase 3.
- `pallets/midnight/src/lib.rs` — pallet that calls these host functions from the runtime. Reading it tells you which host fns fire on which runtime paths.
- `runtime/src/lib.rs` (lines around 1153–1186) — `MidnightRuntimeApi` impl; the RPC methods in Phase 6 call through this.
- The upstream node's top-level `Cargo.toml` — the exact crate tags to pin against in `full-node/Cargo.toml`. Do not drift.

## 7. Open questions

Resolve before committing major work:

1. **Can `midnight-ledger` and siblings build cleanly as external deps from outside the upstream Midnight repo?** They look library-shaped, but if they implicitly depend on a globally-init'd `ledger-storage` handle established by `midnight-node-ledger`'s lifecycle, we inherit that coupling even though we're not linking `midnight-node-ledger`. Validate with a 1-hour spike: write a minimal binary that depends on `midnight-ledger` alone, opens a ParityDB, and calls `apply_transaction`. If it "just works," we're good. If it needs `midnight-node-ledger`'s init code, port that init code (it's ~50 lines) into smoldot's `MidnightHostCtx` setup.
2. **`parity-db` version alignment.** `midnight-storage` uses a specific `parity-db` version; smoldot doesn't use `parity-db` today. Verify there's no transitive conflict with smoldot's sqlite crates.
3. **Runtime-upgrade handling.** When `Core_execute_block` returns a new runtime code, smoldot re-instantiates the WASM. Does the new runtime potentially call a *different* set of ledger bridge functions (e.g. a future `ext_ledger_9_bridge_*`)? If yes, Phase 1's scaffolding needs a versioning layer.
4. **State-proof symmetry.** Smoldot serves state proofs to peers. The Midnight ledger's state is *not* in the Substrate trie, so peer state-proof requests can't return ledger state. Confirm this is already the case in the upstream Midnight node (ledger state is served only via custom RPC, not via Substrate state_* RPC / state-proof protocol). If the upstream serves it via state_*, we have a bigger problem than anticipated.
5. **ZK proving feature flag.** `midnight-ledger` has a `proving` feature. Smoldot as a reader only ever *verifies* proofs — does `proving` need to be on, or can we use a verify-only feature to shrink the dep graph?

Answer OQ#1 and OQ#5 first; they materially affect Phase 2 scoping.

## 8. Tests and success criteria

Integration test harness: a single `cargo test --release --test midnight_sync` that spins up the upstream Midnight `CFG_PRESET=dev` docker image, starts smoldot against it, and asserts head parity over a fixed window.

- **Phase 0 acceptance.** Against a Midnight dev node for 30 minutes: smoldot connects, warp-sync completes, finalized head advances monotonically, no panic.
- **Phase 1 acceptance.** Smoldot logs warnings for every host function call (proves dispatch works). No runtime instantiation errors.
- **Phase 2 acceptance.** Read-only RPC passthrough methods (the subset that doesn't need Phase 4) return bytes-identical output to the upstream node for 100 random queries.
- **Phase 3 acceptance.** Smoldot restart mid-sync resumes at the prior finalized head without reinitializing the ledger DB.
- **Phase 4 acceptance.** 500 consecutive blocks execute; each `ledger_state_root` matches the upstream node's.
- **Phase 5 acceptance.** Same 500-block window passes `check_inherents` without warnings.
- **Phase 6 acceptance.** All nine `midnight_*` RPC methods byte-match the upstream node for 100 random queries.

Regression: `cargo tree --package smoldot-full-node | grep -E '^(sp-|sc-|frame-)'` must remain empty at every phase boundary. This check should be a CI assertion once Phase 2 lands.

## 9. Non-decisions (resolve later)

- Whether to publish the Midnight-integrated binary as a separate crate (`smoldot-midnight`) or as a feature flag on upstream `smoldot-full-node`.
- Light-base support: almost certainly no (the ledger is too heavy), but worth explicitly closing.
- A `v9`-capable version-routing layer, once Midnight cuts the next ledger version.
- Pruning policy for the ledger DB (mirror the upstream or define our own).

## 10. Browser quickstart

Practical walk-through for running `smoldot-light-wasm` in a browser tab against a live Midnight node. Verifies the work landed under §3.1 + Phase 0/1 plus the wasm-node packaging changes.

What you'll have at the end: a Chromium tab running smoldot-light, peering with a Midnight validator over libp2p-WebSocket, warp-syncing the chain, and following both new + finalized heads via JSON-RPC subscriptions — independently verifying GRANDPA finality the whole way.

### 10.1 Prerequisites

- Docker (for the Midnight node)
- Rust toolchain with `wasm32-unknown-unknown` target installed (`rustup target add wasm32-unknown-unknown`)
- Node.js 20+ and npm
- Python 3 (for the trivial static file server, optional — can substitute any `http.server`-equivalent)
- Optional, only for the headless harness: Playwright + a Chromium download

### 10.2 Stand up a Midnight node with a libp2p WebSocket listener

You need a Midnight node reachable from the browser. Browsers cannot open raw TCP sockets, so the node must advertise a libp2p `/ws` (or `/wss`) multiaddr. Two paths:

**Path A — solo dev node (simplest, no Cardano dependencies).** Run the upstream Midnight node's standalone dev preset. To make it browser-reachable, start it with a libp2p WebSocket listener, e.g. `--listen-addr=/ip4/0.0.0.0/tcp/30333` (default) **and** `--listen-addr=/ip4/0.0.0.0/tcp/30343/ws`. Map both ports to the host. (Note: passing `--listen-addr` *replaces* the defaults, so you must list TCP explicitly if you also want validator-to-validator TCP peering — this matters when you have more than one validator.)

**Path B — local-environment (full Cardano-backed stack).** Bring up the upstream Midnight `local-environment` docker-compose. Apply the same dual-listen change to one of the validator nodes' entrypoints (TCP for validator-to-validator peering, plus a `/ws` listener for the browser), and expose its WS port to the host. The chain id will be `localenv1`, with cNIGHT + governance contracts active.

Either way, by the end of §10.2 you should have a node where `system_localListenAddresses` (legacy JSON-RPC) returns at least one multiaddr containing `/ws`, and that multiaddr's IP+port are reachable from your laptop.

### 10.3 Build the smoldot browser bundle with the `midnight` feature

```bash
cd wasm-node/javascript
npm install
npm run build:midnight
```

`build:midnight` is `prepare.mjs --release --midnight` followed by the TypeScript build. Internally it runs `cargo build --package smoldot-light-wasm --target wasm32-unknown-unknown --no-default-features --features midnight`, base64-deflates the resulting wasm into chunks under `src/internals/bytecode/`, and emits `dist/`. The `--features midnight` is what registers the 22 `ext_ledger_8_bridge_*` host-function names so Midnight's runtime instantiates instead of failing with `UnresolvedFunctionImport`.

Sanity check (must be empty):
```bash
cargo tree --package smoldot-full-node | grep -E '^(sp-|sc-|frame-)'
```

### 10.4 Generate a smoldot-ready chain spec

Smoldot needs the chain spec in **raw** form *and* with a top-level `genesisHeader` field. Without `genesisHeader`, smoldot's default genesis-hash reconstruction is wrong for Midnight (its genesis carries an MNSV consensus digest item and a non-empty extrinsics root) and every libp2p substream negotiation fails.

Inside the running Midnight node container, generate the raw spec:
```bash
docker exec <node-container> /midnight-node build-spec --chain=<input-spec> --raw --disable-default-bootnode > /tmp/midnight-raw.json
```
For dev mode, `--chain=""` and the binary will use the embedded dev preset. For local-environment, the spec the node was started with lives in the shared volume as `/shared/chain-spec.json`.

Then patch in `genesisHeader` + bootnodes via the helper:
```bash
node demo/prep-midnight-spec.mjs /tmp/midnight-raw.json ../../demo-chain-specs/midnight-dev.json ws://127.0.0.1:<rpc-port>
```

The third argument is the running node's JSON-RPC WebSocket URL (legacy `system_localListenAddresses` and `chain_getHeader` are the two RPCs needed). The helper:

- calls `chain_getBlockHash(0)` and `chain_getHeader(<genesis>)`,
- SCALE-encodes the resulting header (the digest items come back already SCALE-encoded as hex strings; the helper concatenates parent_hash + compact(0) + state_root + extrinsics_root + compact(len(logs)) + logs),
- writes that as the top-level `genesisHeader` field,
- pulls `system_localListenAddresses` and overwrites `bootNodes` with whatever the node advertises (the browser will skip multiaddrs it can't reach).

If the warning at the end says "0 WS-capable" addresses, the node isn't listening on `/ws` and you missed a step in §10.2.

### 10.5 Smoke-test in a real browser tab

```bash
cd wasm-node/javascript
python3 -m http.server 8765
```

Open `http://127.0.0.1:8765/wasm-node/javascript/demo/midnight-browser.html?spec=/demo-chain-specs/midnight-dev.json` (the `spec=` query param is optional; it defaults to the relative path `../../demo-chain-specs/midnight-dev.json`).

Note: the static server has to be rooted at the repo root so both `/wasm-node/javascript/dist/...` and `/demo-chain-specs/...` resolve under one origin. If you `cd` into a subdirectory before serving, paths break.

You should see the page report:
```
Smoldot v2.0.40
Chain initialization complete for ... Genesis hash: 0x...
finalized #N parent=0x...
new       #N
new       #N+1
finalized #N+1 …
```

Open DevTools → Network and you'll see one `101 Switching Protocols` row — that's the libp2p WebSocket connection to the validator. Open DevTools → Console for the same log lines (the demo `log()` function writes to both the page DOM and `console.log`).

### 10.6 Optional — headless test for CI

```bash
cd wasm-node/javascript
npm install --no-save playwright
npx playwright install chromium     # ~92 MB download, one-time
node demo/midnight-browser-test.mjs
```

The harness runs the same path as §10.5 in headless Chromium, exits 0 once it has observed at least one `finalized #` and one `new       #` console event, exits 1 on timeout or page error. Useful as a regression check; not appropriate to bundle in the smoldot package.json's main `test` script (Playwright + Chromium is too heavy a dep tree for a default test run).

### 10.7 Teardown

Stop the Midnight node container(s) per the upstream Midnight node's docs. Smoldot side has no persistent state to clean — the wasm runs entirely in the page's tab; closing the tab is sufficient.

### 10.8 What does and doesn't work in this build

Works in the browser today:

- libp2p peering via `/ws` (and `/wss`) transports
- warp sync to the finalized tip
- GRANDPA finality verification (independently re-verified against the chain spec's authority set + every authority-set transition since)
- header subscriptions (`chain_subscribeNewHeads`, `chain_subscribeFinalizedHeads`)
- proof-verified storage reads via `state_getStorage`, including `system.account` balances
- standard Substrate `system_*` and `chain_*` JSON-RPC for non-ledger queries

Not in this build:

- Decoding zswap-internal types or executing block bodies that traverse the ledger bridge — the 22 `ext_ledger_8_bridge_*` host fns return Phase-1 stub defaults. Lane C (Phases 2–4 of this spec) is the path to fix that.
- `wss://` against a remote (non-localhost) host — needs a TLS-terminated WS endpoint and a `forbidNonLocalWs: false` flag on `smoldot.start({...})`. Trivial config change once you have the cert.
- Submitting Midnight transactions that need zswap proving. Out of scope for any browser smoldot build (proving keys + prover are too large), and arguably out of scope for smoldot at all.
