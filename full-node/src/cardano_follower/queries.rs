// Smoldot
// Copyright (C) 2019-2026  Parity Technologies (UK) Ltd.
// SPDX-License-Identifier: GPL-3.0-or-later WITH Classpath-exception-2.0
//
// Raw SQL queries for the ntobsrve inherent producer. Ported verbatim from
// `mn2/primitives/mainchain-follower/src/db/queries/cnight_observation.rs`.
// The SQL strings are preserved character-for-character — any rewording
// would be risky because these queries interact with specific db-sync
// indexes (`idx_tx_out_address`, `idx_ma_tx_out_id_ident`, etc.) and
// changing their shape can silently blow out query latency.
//
// Parameter binding conventions:
//   * `smart_contract_address` — bech32 string
//   * `*_ident` — db-sync's internal `multi_asset.id` (i64), resolved via
//     the multi-asset cache in `cnight.rs`
//   * `start`, `end` — `CardanoPosition`s defining the [inclusive, exclusive)
//     range; see mn2's `get_utxos_up_to_capacity` for the end-inclusion
//     subtlety
//   * `limit`, `offset` — capacity controls; `limit < i32::MAX` asserted by
//     the caller

// Same deal as `cnight.rs`: only `build_ntobsrve_payload` reaches these
// until CA-2.4 wires the producer into block import.
#![allow(dead_code)]

use crate::cardano_follower::rows::{
    AssetCreateRow, AssetSpendRow, BlockRow, DeregistrationRow, GovernanceBodyUtxoRow,
    RegistrationRow,
};
use crate::cardano_follower::types::CardanoPosition;
use sqlx::{PgPool, postgres::PgRow, Row};

/// Resolve `(policy_id, asset_name)` to db-sync's internal `multi_asset.id`.
/// Returns `None` when the multi-asset row doesn't exist yet — typical for
/// Cardano tokens that have never been minted. Matches
/// `mn2/primitives/mainchain-follower/src/db/multi_asset_cache.rs`.
pub async fn resolve_multi_asset_ident(
    pool: &PgPool,
    policy_id: &[u8],
    asset_name: &[u8],
) -> Result<Option<i64>, sqlx::Error> {
    let row: Option<PgRow> =
        sqlx::query("SELECT id FROM multi_asset WHERE policy = $1 AND name = $2")
            .bind(policy_id)
            .bind(asset_name)
            .fetch_optional(pool)
            .await?;
    Ok(row.map(|r| r.get::<i64, _>("id")))
}

/// Fetch a single block row by its 32-byte hash. Mirrors mn2's
/// `get_block_by_hash`.
pub async fn get_block_by_hash(
    pool: &PgPool,
    hash: &[u8; 32],
) -> Result<Option<BlockRow>, sqlx::Error> {
    sqlx::query_as::<_, BlockRow>(
        r#"
SELECT
    block_no AS block_number,
    hash,
    epoch_no AS epoch_number,
    slot_no AS slot_number,
    time,
    tx_count
FROM block
WHERE hash = $1
"#,
    )
    .bind(&hash[..])
    .fetch_optional(pool)
    .await
}

/// Ported verbatim from `mn2/.../cnight_observation.rs::get_registrations`.
/// Returns UTxOs sitting at `smart_contract_address` that carry the auth
/// token (quantity 1) within the half-open range `[start, end)`.
#[allow(clippy::too_many_arguments)]
pub async fn get_registrations(
    pool: &PgPool,
    smart_contract_address: &str,
    auth_token_ident: i64,
    start: &CardanoPosition,
    end: &CardanoPosition,
    limit: usize,
    offset: usize,
) -> Result<Vec<RegistrationRow>, sqlx::Error> {
    assert!(limit < i32::MAX as usize);
    assert!(offset < i32::MAX as usize);
    sqlx::query_as::<_, RegistrationRow>(
        r#"
SELECT
    datum.value::jsonb AS full_datum,
    block.block_no AS block_number,
    block.hash AS block_hash,
    block.time AS block_timestamp,
    tx.block_index AS tx_index_in_block,
    tx.hash AS tx_hash,
    tx_out.index AS utxo_index
FROM block
    JOIN tx ON tx.block_id = block.id
    JOIN tx_out ON tx_out.tx_id = tx.id
    JOIN datum ON tx_out.data_hash = datum.hash
    JOIN ma_tx_out ON ma_tx_out.tx_out_id = tx_out.id
WHERE block.block_no >= $3 AND block.block_no <= $5
    AND tx_out.address = $1
    AND ma_tx_out.ident = $2
    AND ma_tx_out.quantity = 1
    AND (block.block_no > $3 OR (block.block_no = $3 AND tx.block_index >= $4))
    AND (block.block_no < $5 OR (block.block_no = $5 AND tx.block_index < $6))
ORDER BY block.block_no, tx.block_index
LIMIT $7 OFFSET $8;
        "#,
    )
    .bind(smart_contract_address)
    .bind(auth_token_ident)
    .bind(start.block_number as i32)
    .bind(start.tx_index_in_block as i32)
    .bind(end.block_number as i32)
    .bind(end.tx_index_in_block as i32)
    .bind(limit as i32)
    .bind(offset as i32)
    .fetch_all(pool)
    .await
}

/// Ported from `mn2/.../cnight_observation.rs::get_deregistrations`.
/// A "deregistration" is an input spending a previous auth-token UTxO at
/// the mapping validator — so this query follows the `tx_in → tx_out`
/// path back to the spent output.
pub async fn get_deregistrations(
    pool: &PgPool,
    smart_contract_address: &str,
    start: &CardanoPosition,
    end: &CardanoPosition,
    limit: usize,
    offset: usize,
) -> Result<Vec<DeregistrationRow>, sqlx::Error> {
    assert!(limit < i32::MAX as usize);
    assert!(offset < i32::MAX as usize);
    sqlx::query_as::<_, DeregistrationRow>(
        r#"
SELECT
    datum.value::jsonb AS full_datum,
    block.block_no AS block_number,
    block.hash AS block_hash,
    block.time AS block_timestamp,
    tx.block_index AS tx_index_in_block,
    tx.hash AS tx_hash,
    tx_tx_out.hash AS utxo_tx_hash,
    tx_out.index AS utxo_index
FROM block
    JOIN tx ON tx.block_id = block.id
    JOIN tx_in ON tx_in.tx_in_id = tx.id
    JOIN tx_out ON tx_out.tx_id = tx_in.tx_out_id
                AND tx_out.index = tx_in.tx_out_index
    JOIN tx AS tx_tx_out ON tx_out.tx_id = tx_tx_out.id
    JOIN datum ON datum.hash = tx_out.data_hash
WHERE block.block_no >= $2 AND block.block_no <= $4
    AND tx_out.address = $1
    AND (block.block_no > $2 OR (block.block_no = $2 AND tx.block_index >= $3))
    AND (block.block_no < $4 OR (block.block_no = $4 AND tx.block_index < $5))
ORDER BY block.block_no, tx.block_index
LIMIT $6 OFFSET $7;
        "#,
    )
    .bind(smart_contract_address)
    .bind(start.block_number as i32)
    .bind(start.tx_index_in_block as i32)
    .bind(end.block_number as i32)
    .bind(end.tx_index_in_block as i32)
    .bind(limit as i32)
    .bind(offset as i32)
    .fetch_all(pool)
    .await
}

/// Ported from `mn2/.../cnight_observation.rs::get_asset_creates`. Returns
/// UTxOs that carry the cNIGHT token — i.e. mint or transfer outputs.
pub async fn get_asset_creates(
    pool: &PgPool,
    ident: i64,
    start: &CardanoPosition,
    end: &CardanoPosition,
    limit: usize,
    offset: usize,
) -> Result<Vec<AssetCreateRow>, sqlx::Error> {
    assert!(limit < i32::MAX as usize);
    assert!(offset < i32::MAX as usize);
    sqlx::query_as::<_, AssetCreateRow>(
        r#"
SELECT
    block.block_no AS block_number,
    block.hash AS block_hash,
    block.time AS block_timestamp,
    tx.block_index AS tx_index_in_block,
    ma_tx_out.quantity::BIGINT AS quantity,
    tx_out.address AS holder_address,
    tx.hash AS tx_hash,
    tx_out.index AS utxo_index
FROM block
    JOIN tx ON tx.block_id = block.id
    JOIN tx_out ON tx_out.tx_id = tx.id
    JOIN ma_tx_out ON ma_tx_out.tx_out_id = tx_out.id
WHERE block.block_no >= $2 AND block.block_no <= $4
    AND ma_tx_out.ident = $1
    AND (block.block_no > $2 OR (block.block_no = $2 AND tx.block_index >= $3))
    AND (block.block_no < $4 OR (block.block_no = $4 AND tx.block_index < $5))
ORDER BY block.block_no, tx.block_index, tx_out.index
LIMIT $6 OFFSET $7;
    "#,
    )
    .bind(ident)
    .bind(start.block_number as i32)
    .bind(start.tx_index_in_block as i32)
    .bind(end.block_number as i32)
    .bind(end.tx_index_in_block as i32)
    .bind(limit as i32)
    .bind(offset as i32)
    .fetch_all(pool)
    .await
}

/// Ported from `mn2/.../cnight_observation.rs::get_asset_spends`. Follows
/// `tx_in` back to the original minter output so we can report both the
/// creating and the spending transaction hashes.
pub async fn get_asset_spends(
    pool: &PgPool,
    ident: i64,
    start: &CardanoPosition,
    end: &CardanoPosition,
    limit: usize,
    offset: usize,
) -> Result<Vec<AssetSpendRow>, sqlx::Error> {
    assert!(limit < i32::MAX as usize);
    assert!(offset < i32::MAX as usize);
    sqlx::query_as::<_, AssetSpendRow>(
        r#"
SELECT
    spending_block.block_no AS block_number,
    spending_block.hash AS block_hash,
    spending_block.time AS block_timestamp,
    spending_tx.block_index AS tx_index_in_block,
    ma_tx_out.quantity::BIGINT AS quantity,
    tx_out.address AS holder_address,
    tx.hash AS utxo_tx_hash,
    tx_out.index AS utxo_index,
    spending_tx.hash AS spending_tx_hash
FROM block AS spending_block
    JOIN tx AS spending_tx ON spending_tx.block_id = spending_block.id
    JOIN tx_in ON tx_in.tx_in_id = spending_tx.id
    JOIN tx_out ON tx_out.tx_id = tx_in.tx_out_id
                AND tx_out.index = tx_in.tx_out_index
    JOIN tx ON tx_out.tx_id = tx.id
    JOIN ma_tx_out ON ma_tx_out.tx_out_id = tx_out.id
WHERE spending_block.block_no >= $2 AND spending_block.block_no <= $4
    AND ma_tx_out.ident = $1
    AND (spending_block.block_no > $2 OR (spending_block.block_no = $2 AND spending_tx.block_index >= $3))
    AND (spending_block.block_no < $4 OR (spending_block.block_no = $4 AND spending_tx.block_index < $5))
ORDER BY spending_block.block_no, spending_tx.block_index, tx_out.index
LIMIT $6 OFFSET $7;
    "#,
    )
    .bind(ident)
    .bind(start.block_number as i32)
    .bind(start.tx_index_in_block as i32)
    .bind(end.block_number as i32)
    .bind(end.tx_index_in_block as i32)
    .bind(limit as i32)
    .bind(offset as i32)
    .fetch_all(pool)
    .await
}

/// Ported verbatim from `mn2/.../db/queries/federated_authority_observation.rs
/// ::get_governance_body_utxo`. Finds the most recent UTxO at a given
/// script address holding a given policy-id asset, as of block
/// `block_number` (inclusive). Returns `None` when no such UTxO exists —
/// mn2 logs a warning and continues with an empty authorities list in
/// that case, and we mirror that behaviour.
pub async fn get_governance_body_utxo(
    pool: &PgPool,
    script_address: &str,
    policy_id: &[u8; 28],
    block_number: u32,
) -> Result<Option<GovernanceBodyUtxoRow>, sqlx::Error> {
    sqlx::query_as::<_, GovernanceBodyUtxoRow>(
        r#"
SELECT
    datum.value::jsonb AS full_datum,
    block.block_no AS block_number,
    block.hash AS block_hash,
    tx.block_index AS tx_index_in_block,
    tx.hash AS tx_hash,
    tx_out.index AS utxo_index
FROM tx_out
    JOIN datum ON tx_out.data_hash = datum.hash
    JOIN tx ON tx.id = tx_out.tx_id
    JOIN block ON block.id = tx.block_id
    JOIN ma_tx_out ON ma_tx_out.tx_out_id = tx_out.id
    JOIN multi_asset ma ON ma.id = ma_tx_out.ident
WHERE tx_out.address = $1
    AND ma.policy = $2
    AND block.block_no <= $3
ORDER BY block.block_no DESC, tx.block_index DESC
LIMIT 1
        "#,
    )
    .bind(script_address)
    .bind(&policy_id[..])
    .bind(block_number as i32)
    .fetch_optional(pool)
    .await
}
