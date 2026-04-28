// Smoldot
// Copyright (C) 2019-2026  Parity Technologies (UK) Ltd.
// SPDX-License-Identifier: GPL-3.0-or-later WITH Classpath-exception-2.0
//
// Orchestration for the `ntobsrve` (native-token observation) inherent.
// Ties together the raw SQL queries in `queries.rs`, the address / datum
// helpers in `cardano_encoding.rs`, and the SCALE payload types in
// `types.rs` to produce a single byte string ready to drop into
// `InherentData::additional` for `BlockBuilder_check_inherents`.
//
// Shape mirrors `mn2/primitives/mainchain-follower/src/data_source/
// cnight_observation.rs`:
//
//   (config, start_cursor, current_tip_hash, tx_capacity)
//     -> resolve multi-asset idents (auth token, cnight token)
//     -> resolve end cursor from current_tip block row
//     -> run 4 queries in parallel (tokio::try_join!)
//     -> translate each row to an ObservedUtxo (with address / datum decode)
//     -> merge + sort + truncate to tx_capacity (preserving full tx groups)
//     -> assemble MidnightObservationTokenMovement { utxos, next_cardano_position }

// Every item in this module is reachable only through `build_ntobsrve_payload`;
// until CA-2.4 wires that call into the block-import path, rustc sees
// everything as dead. Silence at module scope.
#![allow(dead_code)]

use crate::cardano_follower::cardano_encoding::{
    CardanoNetworkId, RegistrationDatumDecodeError, bech32_to_reward_address_bytes,
    decode_registration_datum,
};
use crate::cardano_follower::config::CNightConfig;
use crate::cardano_follower::queries::{
    get_asset_creates, get_asset_spends, get_block_by_hash, get_deregistrations,
    get_registrations, resolve_multi_asset_ident,
};
use crate::cardano_follower::rows::{
    AssetCreateRow, AssetSpendRow, DeregistrationRow, RegistrationRow,
};
use crate::cardano_follower::types::{
    CardanoPosition, CreateData, DeregistrationData, McBlockHash, McTxHash,
    MidnightObservationTokenMovement, ObservedUtxo, ObservedUtxoData, ObservedUtxoHeader,
    RegistrationData, SpendData, TimestampUnixMillis, UtxoIndexInTx,
};
use async_compat::CompatExt as _;
use cardano_serialization_lib as csl;
use parity_scale_codec::Encode;
use sqlx::PgPool;

/// Errors raised while producing an `ntobsrve` payload. Every one of these
/// is fatal for the current block; the full-node wraps them into a
/// `failed-block-verification` and moves on, same as with other inherent
/// errors.
#[derive(Debug, derive_more::Display, derive_more::Error)]
pub enum NtObsrveError {
    #[display("db-sync query failed: {_0}")]
    Query(sqlx::Error),
    #[display("mapping validator address invalid bech32: {_0}")]
    MappingValidatorBech32(#[error(not(source))] String),
    #[display("mapping validator address is not a valid payment address")]
    MappingValidatorNotPayment,
    #[display("mapping validator address carries no script hash credential")]
    MappingValidatorNotScript,
    #[display("parent block {hash} not found in db-sync")]
    ParentBlockMissing {
        #[error(not(source))]
        hash: String,
    },
}

/// The upstream ntobsrve producer applies this overestimate to go from
/// "transactions" to "UTxO rows" when setting the SQL LIMIT. Kept exactly
/// the same here so query costs match.
const UTXO_CAPACITY_MULTIPLIER: usize = 64;

/// Tip of the "one payload per block" contract: how many transactions the
/// Midnight runtime is willing to accept inside a single inherent. mn2's
/// runtime API exposes `get_utxo_capacity_per_block()`; we hard-code the
/// current value (128) and will surface it through a config flag once we
/// need to vary it. Keeping this here — rather than making callers pass it
/// in — mirrors how mn2 loads it once per block from the runtime.
pub const DEFAULT_TX_CAPACITY_PER_BLOCK: usize = 128;

/// Encode an `ntobsrve` payload for a block being verified.
///
/// * `pool` — sqlx pool owned by the `CardanoFollower`.
/// * `config` — loaded from `--cardano-cnight-config-path`.
/// * `start_cursor` — the `CardanoPosition` the Midnight chain last
///   observed. For the first block after a warp sync this is the cursor
///   persisted in the sidecar SQLite (see `cursor.rs`); for subsequent
///   blocks it's the cursor produced by the previous block's inherent.
/// * `current_tip_hash` — the Cardano block hash the Midnight block
///   purports to observe up to. Determined from the Midnight block's
///   observation pallet (not yet wired in Phase CA-2; CA-4 lifts this).
/// * `tx_capacity` — upper bound on transactions per payload.
///
/// Returns the SCALE-encoded `MidnightObservationTokenMovement` bytes
/// alongside the updated cursor for the next block.
pub async fn build_ntobsrve_payload(
    pool: &PgPool,
    config: &CNightConfig,
    start_cursor: &CardanoPosition,
    current_tip_hash: McBlockHash,
    tx_capacity: usize,
) -> Result<(Vec<u8>, CardanoPosition), NtObsrveError> {
    // 1. Parse the mapping-validator bech32 once per call. Same shape as
    //    mn2's error surface — the address is static per chain so these
    //    errors are effectively "bad config file".
    let mapping_validator_addr = csl::Address::from_bech32(&config.mapping_validator_address)
        .map_err(|e| NtObsrveError::MappingValidatorBech32(e.to_string()))?;
    let cardano_network_raw = mapping_validator_addr
        .network_id()
        .map_err(|e| NtObsrveError::MappingValidatorBech32(e.to_string()))?;
    let cardano_network = CardanoNetworkId(cardano_network_raw);

    let mapping_validator_enterprise = csl::EnterpriseAddress::from_address(&mapping_validator_addr)
        .ok_or(NtObsrveError::MappingValidatorNotPayment)?;
    let mapping_validator_script = mapping_validator_enterprise
        .payment_cred()
        .to_scripthash()
        .ok_or(NtObsrveError::MappingValidatorNotScript)?;
    let mapping_validator_policy_id = mapping_validator_script.to_bytes();

    // 2. Resolve multi-asset idents. Both can legitimately be `None` on a
    //    freshly-started Cardano network where neither token has been
    //    minted yet — in which case upstream returns empty rows for those
    //    two branches.
    let auth_token_ident = resolve_multi_asset_ident(
        pool,
        &mapping_validator_policy_id,
        config.auth_token_asset_name.as_bytes(),
    )
    .compat()
    .await
    .map_err(NtObsrveError::Query)?;
    let cnight_ident = resolve_multi_asset_ident(
        pool,
        &config.cnight_policy_id,
        config.cnight_asset_name.as_bytes(),
    )
    .compat()
    .await
    .map_err(NtObsrveError::Query)?;

    // 3. Resolve the end position from the current-tip block hash. Matches
    //    `crate::db::get_block_by_hash(..).increment()` in mn2.
    let tip_row = get_block_by_hash(pool, &current_tip_hash.0)
        .compat()
        .await
        .map_err(NtObsrveError::Query)?
        .ok_or_else(|| NtObsrveError::ParentBlockMissing {
            hash: hex::encode(current_tip_hash.0),
        })?;
    let end = CardanoPosition {
        block_hash: current_tip_hash,
        block_number: tip_row.block_number as u32,
        block_timestamp: TimestampUnixMillis(tip_row.time.and_utc().timestamp_millis()),
        // `increment()` — the upstream treats `tip` as the last observable
        // position, so the half-open upper bound is `tip.tx_index + 1`.
        tx_index_in_block: (tip_row.tx_count.max(0) as u32),
    };

    let utxo_capacity = tx_capacity.saturating_mul(UTXO_CAPACITY_MULTIPLIER);

    // 4. Four parallel queries. Two of them may short-circuit to "no rows"
    //    when the underlying ident is None, matching upstream's behaviour.
    let (registrations, deregistrations, creates, spends) = {
        let registrations_fut = async {
            match auth_token_ident {
                Some(ident) => get_registrations(
                    pool,
                    &config.mapping_validator_address,
                    ident,
                    start_cursor,
                    &end,
                    utxo_capacity,
                    0,
                )
                .compat()
                .await
                .map_err(NtObsrveError::Query),
                None => Ok(Vec::new()),
            }
        };
        let deregistrations_fut = async {
            get_deregistrations(
                pool,
                &config.mapping_validator_address,
                start_cursor,
                &end,
                utxo_capacity,
                0,
            )
            .compat()
            .await
            .map_err(NtObsrveError::Query)
        };
        let creates_fut = async {
            match cnight_ident {
                Some(ident) => get_asset_creates(pool, ident, start_cursor, &end, utxo_capacity, 0)
                    .compat()
                    .await
                    .map_err(NtObsrveError::Query),
                None => Ok(Vec::new()),
            }
        };
        let spends_fut = async {
            match cnight_ident {
                Some(ident) => get_asset_spends(pool, ident, start_cursor, &end, utxo_capacity, 0)
                    .compat()
                    .await
                    .map_err(NtObsrveError::Query),
                None => Ok(Vec::new()),
            }
        };
        // `futures::try_join!` gives us cooperative parallelism under smol;
        // each future wraps its own `Compat`, so the tokio reactor reaches
        // the sqlx I/O regardless of outer executor.
        futures_util::try_join!(
            registrations_fut,
            deregistrations_fut,
            creates_fut,
            spends_fut
        )?
    };

    // 5. Convert rows -> ObservedUtxo, logging and skipping malformed ones
    //    (same "continue on error" policy as upstream).
    let mut utxos: Vec<ObservedUtxo> = Vec::with_capacity(
        registrations.len() + deregistrations.len() + creates.len() + spends.len(),
    );

    for row in registrations {
        if let Some(utxo) = registration_row_to_utxo(cardano_network, row) {
            utxos.push(utxo);
        }
    }
    for row in deregistrations {
        if let Some(utxo) = deregistration_row_to_utxo(cardano_network, row) {
            utxos.push(utxo);
        }
    }
    for row in creates {
        if let Some(utxo) = asset_create_row_to_utxo(cardano_network, row) {
            utxos.push(utxo);
        }
    }
    for row in spends {
        if let Some(utxo) = asset_spend_row_to_utxo(cardano_network, row) {
            utxos.push(utxo);
        }
    }

    // 6. Sort + tx-bounded truncate, preserving whole-tx groups.
    utxos.sort();
    let mut truncated: Vec<ObservedUtxo> = Vec::with_capacity(utxos.len());
    let mut num_txs = 0usize;
    let mut cur_tx: Option<CardanoPosition> = None;
    for utxo in utxos {
        if cur_tx
            .as_ref()
            .map_or(true, |tx| tx < &utxo.header.tx_position)
        {
            num_txs += 1;
            cur_tx = Some(utxo.header.tx_position.clone());
        }
        if num_txs == tx_capacity + 1 {
            break;
        }
        truncated.push(utxo);
    }

    // 7. Next cursor:
    //    * If we exhausted capacity (found more txs than we could take),
    //      next = last truncated utxo's position + 1.
    //    * Otherwise we're caught up to `end`.
    let next_cursor = if num_txs > tx_capacity {
        truncated
            .last()
            .map_or_else(|| start_cursor.clone(), |u| u.header.tx_position.clone())
            .increment()
    } else {
        end
    };

    let payload = MidnightObservationTokenMovement {
        utxos: truncated,
        next_cardano_position: next_cursor.clone(),
    };

    Ok((payload.encode(), next_cursor))
}

fn registration_row_to_utxo(
    network: CardanoNetworkId,
    row: RegistrationRow,
) -> Option<ObservedUtxo> {
    let header = header_from_registration(&row);
    match decode_registration_datum(network, &row.full_datum) {
        Ok((cardano_reward_address, dust_public_key)) => Some(ObservedUtxo {
            header,
            data: ObservedUtxoData::Registration(RegistrationData {
                cardano_reward_address,
                dust_public_key,
            }),
        }),
        Err(e) => {
            eprintln!(
                "cnight: skipping registration at tx_hash={}: {e}",
                hex::encode(&row.tx_hash)
            );
            skip_malformed::<RegistrationDatumDecodeError>();
            None
        }
    }
}

fn deregistration_row_to_utxo(
    network: CardanoNetworkId,
    row: DeregistrationRow,
) -> Option<ObservedUtxo> {
    let header = header_from_deregistration(&row);
    match decode_registration_datum(network, &row.full_datum) {
        Ok((cardano_reward_address, dust_public_key)) => Some(ObservedUtxo {
            header,
            data: ObservedUtxoData::Deregistration(DeregistrationData {
                cardano_reward_address,
                dust_public_key,
            }),
        }),
        Err(e) => {
            eprintln!(
                "cnight: skipping deregistration at tx_hash={}: {e}",
                hex::encode(&row.tx_hash)
            );
            None
        }
    }
}

fn asset_create_row_to_utxo(
    network: CardanoNetworkId,
    row: AssetCreateRow,
) -> Option<ObservedUtxo> {
    let owner = bech32_to_reward_address_bytes(network, &row.holder_address)?;
    let tx_hash_arr = to_32_bytes(&row.tx_hash)?;
    Some(ObservedUtxo {
        header: ObservedUtxoHeader {
            tx_position: CardanoPosition {
                block_hash: McBlockHash(to_32_bytes(&row.block_hash)?),
                block_number: row.block_number as u32,
                block_timestamp: TimestampUnixMillis(
                    row.block_timestamp.and_utc().timestamp_millis(),
                ),
                tx_index_in_block: row.tx_index_in_block as u32,
            },
            tx_hash: McTxHash(tx_hash_arr),
            utxo_tx_hash: McTxHash(tx_hash_arr),
            utxo_index: UtxoIndexInTx(row.utxo_index as u16),
        },
        data: ObservedUtxoData::AssetCreate(CreateData {
            value: row.quantity as u128,
            owner,
            utxo_tx_hash: McTxHash(tx_hash_arr),
            utxo_tx_index: row.utxo_index as u16,
        }),
    })
}

fn asset_spend_row_to_utxo(
    network: CardanoNetworkId,
    row: AssetSpendRow,
) -> Option<ObservedUtxo> {
    let owner = bech32_to_reward_address_bytes(network, &row.holder_address)?;
    let utxo_tx_hash_arr = to_32_bytes(&row.utxo_tx_hash)?;
    let spending_tx_hash_arr = to_32_bytes(&row.spending_tx_hash)?;
    Some(ObservedUtxo {
        header: ObservedUtxoHeader {
            tx_position: CardanoPosition {
                block_hash: McBlockHash(to_32_bytes(&row.block_hash)?),
                block_number: row.block_number as u32,
                block_timestamp: TimestampUnixMillis(
                    row.block_timestamp.and_utc().timestamp_millis(),
                ),
                tx_index_in_block: row.tx_index_in_block as u32,
            },
            tx_hash: McTxHash(spending_tx_hash_arr),
            utxo_tx_hash: McTxHash(utxo_tx_hash_arr),
            utxo_index: UtxoIndexInTx(row.utxo_index as u16),
        },
        data: ObservedUtxoData::AssetSpend(SpendData {
            value: row.quantity as u128,
            owner,
            utxo_tx_hash: McTxHash(utxo_tx_hash_arr),
            utxo_tx_index: row.utxo_index as u16,
            spending_tx_hash: McTxHash(spending_tx_hash_arr),
        }),
    })
}

fn header_from_registration(row: &RegistrationRow) -> ObservedUtxoHeader {
    // For registrations, `utxo_tx_hash == tx_hash` (the datum is attached
    // to the output produced by this very tx, not a spent one).
    let arr = to_32_bytes(&row.tx_hash).unwrap_or([0; 32]);
    ObservedUtxoHeader {
        tx_position: CardanoPosition {
            block_hash: McBlockHash(to_32_bytes(&row.block_hash).unwrap_or([0; 32])),
            block_number: row.block_number as u32,
            block_timestamp: TimestampUnixMillis(
                row.block_timestamp.and_utc().timestamp_millis(),
            ),
            tx_index_in_block: row.tx_index_in_block as u32,
        },
        tx_hash: McTxHash(arr),
        utxo_tx_hash: McTxHash(arr),
        utxo_index: UtxoIndexInTx(row.utxo_index as u16),
    }
}

fn header_from_deregistration(row: &DeregistrationRow) -> ObservedUtxoHeader {
    ObservedUtxoHeader {
        tx_position: CardanoPosition {
            block_hash: McBlockHash(to_32_bytes(&row.block_hash).unwrap_or([0; 32])),
            block_number: row.block_number as u32,
            block_timestamp: TimestampUnixMillis(
                row.block_timestamp.and_utc().timestamp_millis(),
            ),
            tx_index_in_block: row.tx_index_in_block as u32,
        },
        tx_hash: McTxHash(to_32_bytes(&row.tx_hash).unwrap_or([0; 32])),
        utxo_tx_hash: McTxHash(to_32_bytes(&row.utxo_tx_hash).unwrap_or([0; 32])),
        utxo_index: UtxoIndexInTx(row.utxo_index as u16),
    }
}

fn to_32_bytes(bytes: &[u8]) -> Option<[u8; 32]> {
    bytes.try_into().ok()
}

// No-op sink so `skip_malformed::<E>` can be used in contexts where we
// want to confirm the compiler's inference of the error type without
// actually doing anything with the value. Occasionally useful for future
// telemetry hooks.
fn skip_malformed<E>() {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_tx_capacity_is_sane() {
        // Upstream's `get_utxo_capacity_per_block` returns 128 on current
        // ledger versions. We hard-code 128; if upstream changes this,
        // the check_inherents verification will complain with a payload
        // length mismatch on real chains — leave a breadcrumb here for
        // the next engineer to flip the constant.
        assert_eq!(DEFAULT_TX_CAPACITY_PER_BLOCK, 128);
        assert_eq!(
            DEFAULT_TX_CAPACITY_PER_BLOCK.saturating_mul(UTXO_CAPACITY_MULTIPLIER),
            8192,
        );
    }

    // Full DB-backed integration tests live in `tests/cardano_follower_integration.rs`
    // (landing alongside CA-2.3 once we have live-Postgres fixture capture
    // infrastructure). Until then, the contract these functions honour is
    // "byte-for-byte match mn2's upstream producer for the same block".
}
