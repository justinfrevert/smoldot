# Cardano-inherents test fixtures

Golden raw-byte fixtures for the `ntobsrve` and `faobsrve` inherent payloads,
captured from a live Midnight chain. Used by round-trip tests in
`full-node/src/cardano_follower/types.rs` and (once Phase CA-1 lands) by
integration tests comparing smoldot-produced bytes against upstream.

## File layout (target — empty until Phase CA-1 captures)

```
cardano-inherents/
  ntobsrve/
    block-N-<hash>.bin         Raw SCALE-encoded MidnightObservationTokenMovement
    block-N-<hash>.json        Same payload decoded to JSON for human review
  faobsrve/
    block-N-<hash>.bin
    block-N-<hash>.json
  README.md                    This file
```

## Capture protocol (Phase CA-1 picks this up)

Real-chain capture requires the full `mn2/local-environment` stack (Cardano
node + db-sync + postgres + Midnight node). Do not try to extract these
from the `CFG_PRESET=dev` dev node — that one fills the inherents from
`mn2/res/dev/*-config.json` rather than Cardano state, so fixtures taken
from it don't exercise the real-db code path.

1. Bring up the stack:

   ```
   cd ../mn2/local-environment
   docker compose up -d cardano-node db-sync postgres midnight-node-1
   # wait for midnight-node-1 to produce blocks (~30s)
   ```

2. Pick 5–10 target block numbers that exercise variety:
   - 1 "empty" block (no UTxO events, no authority changes)
   - 2 blocks containing `AssetCreate` / `AssetSpend`
   - 1 block containing `Registration` or `Deregistration`
   - 1 block containing a `faobsrve` authority-set change

3. For each block, hit `midnight-node-1`'s RPC `chain_getBlock(hash)` and
   locate the inherent extrinsics. The extrinsic body is an unsigned
   transaction wrapping a pallet call whose first arg is the inherent
   payload. Strip the extrinsic header + pallet/call indices, extract the
   payload bytes, and write them to `block-N-<hash>.bin`. Also dump the
   human-readable JSON (via `Encode::encode` + serde_json on the decoded
   struct) to `block-N-<hash>.json`.

4. Commit the `.bin` files (binary, small — hundreds of bytes each) and the
   `.json` files (diff-friendly review material).

Until that protocol is scripted, the synthetic round-trip tests in
`full-node/src/cardano_follower/types.rs::tests` are what guarantee
byte-stability. Those cover every variant of `ObservedUtxoData` and both
inherent roots, but they cannot catch upstream schema drift — that's what
the real-chain fixtures will catch.
