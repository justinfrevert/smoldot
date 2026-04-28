// Smoldot
// Copyright (C) 2019-2026  Parity Technologies (UK) Ltd.
// SPDX-License-Identifier: GPL-3.0-or-later WITH Classpath-exception-2.0
//
// Row types for the ntobsrve SQL queries, translated from
// `mn2/primitives/mainchain-follower/src/db/{types.rs,queries/cnight_observation.rs}`.
// Column names and types mirror the upstream row structs exactly so the
// queries in `queries.rs` can be read side-by-side with the mn2 source.
//
// Every field here is what `sqlx` will populate from a single SELECT column;
// higher-level post-processing (address conversion, Plutus datum decoding)
// lives in the orchestration code in `cnight.rs`.

// `sqlx::FromRow` constructs these from query results, which counts as a
// use — but cargo reports some fields as "never read" when they're only
// consumed via struct pattern bindings or moves in CA-2 code that isn't
// yet compiled in. Silenced at module scope; CA-2.4 will exercise them.
#![allow(dead_code)]

use sqlx::FromRow;
use sqlx::types::chrono::NaiveDateTime;

/// A single Cardano block row fetched by its hash. Used to translate the
/// Midnight `ntobsrve` `current_tip` block hash into a concrete
/// `CardanoPosition`.
#[derive(Debug, Clone, FromRow)]
pub struct BlockRow {
    pub block_number: i32,
    pub hash: Vec<u8>,
    pub epoch_number: i32,
    pub slot_number: i64,
    pub time: NaiveDateTime,
    pub tx_count: i64,
}

/// One row from the registrations query. `full_datum` is the Plutus datum
/// serialized as JSON by db-sync (`datum.value::jsonb`); decoding into a
/// Cardano credential + dust public key happens in `cardano_encoding.rs`.
#[derive(Debug, Clone, FromRow)]
pub struct RegistrationRow {
    pub full_datum: serde_json::Value,
    pub block_number: i32,
    pub block_hash: Vec<u8>,
    pub block_timestamp: NaiveDateTime,
    pub tx_index_in_block: i32,
    pub tx_hash: Vec<u8>,
    pub utxo_index: i32,
}

/// Shape of a deregistration row. The deregistration query also surfaces
/// `utxo_tx_hash` separately from `tx_hash`: the spending tx is what
/// consumed the UTxO, while `utxo_tx_hash` is the original creator.
#[derive(Debug, Clone, FromRow)]
pub struct DeregistrationRow {
    pub full_datum: serde_json::Value,
    pub block_number: i32,
    pub block_hash: Vec<u8>,
    pub block_timestamp: NaiveDateTime,
    pub tx_index_in_block: i32,
    pub tx_hash: Vec<u8>,
    pub utxo_tx_hash: Vec<u8>,
    pub utxo_index: i32,
}

/// Row for an asset-create event: a UTxO that holds the cNIGHT token with
/// a given quantity. `holder_address` is the Cardano bech32 address of the
/// UTxO owner — converted to the 29-byte reward-address form in
/// `cardano_encoding.rs`.
#[derive(Debug, Clone, FromRow)]
pub struct AssetCreateRow {
    pub block_number: i32,
    pub block_hash: Vec<u8>,
    pub block_timestamp: NaiveDateTime,
    pub tx_index_in_block: i32,
    pub quantity: i64,
    pub holder_address: String,
    pub tx_hash: Vec<u8>,
    pub utxo_index: i32,
}

/// Row for an asset-spend event. Distinct from `AssetCreateRow` because the
/// query joins across `tx_in` → creator tx, so `utxo_tx_hash` and
/// `spending_tx_hash` name different transactions.
#[derive(Debug, Clone, FromRow)]
pub struct AssetSpendRow {
    pub block_number: i32,
    pub block_hash: Vec<u8>,
    pub block_timestamp: NaiveDateTime,
    pub tx_index_in_block: i32,
    pub quantity: i64,
    pub holder_address: String,
    pub utxo_tx_hash: Vec<u8>,
    pub utxo_index: i32,
    pub spending_tx_hash: Vec<u8>,
}

/// One row from the governance-body UTXO query. The producer only needs
/// the latest row (up to and including the target mainchain block) per
/// governance body, so the query is `ORDER BY ... DESC LIMIT 1` and we
/// receive `Option<Self>` rather than `Vec<Self>`.
///
/// Upstream: `mn2/.../db/types.rs::GovernanceBodyUtxoRow`.
#[derive(Debug, Clone, FromRow)]
pub struct GovernanceBodyUtxoRow {
    pub full_datum: serde_json::Value,
    pub block_number: i32,
    pub block_hash: Vec<u8>,
    pub tx_index_in_block: i32,
    pub tx_hash: Vec<u8>,
    pub utxo_index: i32,
}
