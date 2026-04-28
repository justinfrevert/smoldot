// Smoldot
// Copyright (C) 2019-2026  Parity Technologies (UK) Ltd.
// SPDX-License-Identifier: GPL-3.0-or-later WITH Classpath-exception-2.0
//
// Orchestration for the `faobsrve` (federated-authority observation)
// inherent. Mirrors
// `mn2/primitives/mainchain-follower/src/data_source/
// federated_authority_observation.rs` — one query per governance body
// (council + technical committee), each returning the most recent UTxO at
// the configured script address holding the configured policy-id asset,
// as of the Cardano block referenced by the Midnight block's `mcsh`
// digest.
//
// Unlike ntobsrve, there's no cursor: `faobsrve` is a point-in-time
// snapshot of two Plutus datums, not a stream of UTxO events.
//
// PlutusData decoding follows the "VersionedMultisig" shape upstream
// documents at `federated_authority_observation.rs:135`:
//
//   [
//     [total_signers: Int, members_map: Map<CborBytes, Sr25519PubKey>],
//     logic_round: Int
//   ]

#![allow(dead_code)]

use crate::cardano_follower::cardano_encoding::CardanoNetworkId;
use crate::cardano_follower::config::FederatedAuthorityConfig;
use crate::cardano_follower::queries::{get_block_by_hash, get_governance_body_utxo};
use crate::cardano_follower::rows::GovernanceBodyUtxoRow;
use crate::cardano_follower::types::{
    AuthorityMemberPublicKey, AuthoritiesData, FederatedAuthorityData, McBlockHash, PolicyId,
};
use async_compat::CompatExt as _;
use cardano_serialization_lib as csl;
use parity_scale_codec::Encode;
use sqlx::PgPool;

/// Errors raised while producing a `faobsrve` payload. Only top-level
/// failures bubble up; per-body datum-decoding problems are logged and
/// folded into an empty authorities list, matching mn2.
#[derive(Debug, derive_more::Display, derive_more::Error)]
pub enum FaObsrveError {
    #[display("db-sync query failed: {_0}")]
    Query(sqlx::Error),
    #[display("parent block {hash} not found in db-sync")]
    ParentBlockMissing {
        #[error(not(source))]
        hash: String,
    },
}

/// Build a `faobsrve` payload for a Midnight block observing up to the
/// Cardano block identified by `mc_block_hash`. Errors are fatal for this
/// block's inherent; per-body malformed datums are logged and produce an
/// empty authorities vec rather than aborting the whole payload.
///
/// See `mn2/.../data_source/federated_authority_observation.rs:38` for the
/// canonical implementation. The `_network` argument is currently unused
/// (the governance-body UTxO post-processing doesn't need network-id),
/// but kept symmetric with the cnight path so a single config can
/// feed both producers without refactoring.
pub async fn build_faobsrve_payload(
    pool: &PgPool,
    config: &FederatedAuthorityConfig,
    _network: CardanoNetworkId,
    mc_block_hash: McBlockHash,
) -> Result<Vec<u8>, FaObsrveError> {
    // Resolve the Cardano block number from its hash. The governance
    // query takes `block_number <= N`, not a cursor range, so we only
    // need a single point-in-time lookup here.
    let block_row = get_block_by_hash(pool, &mc_block_hash.0)
        .compat()
        .await
        .map_err(FaObsrveError::Query)?
        .ok_or_else(|| FaObsrveError::ParentBlockMissing {
            hash: hex::encode(mc_block_hash.0),
        })?;
    let block_number = block_row.block_number as u32;

    // Query council and technical committee UTxOs in parallel. Both are
    // independent — a failure on one doesn't invalidate the other; a
    // malformed datum on one produces an empty list for that body only.
    let (council_row, technical_committee_row) = {
        let council_fut = async {
            get_governance_body_utxo(
                pool,
                &config.council_address,
                &config.council_policy_id,
                block_number,
            )
            .compat()
            .await
            .map_err(FaObsrveError::Query)
        };
        let tc_fut = async {
            get_governance_body_utxo(
                pool,
                &config.technical_committee_address,
                &config.technical_committee_policy_id,
                block_number,
            )
            .compat()
            .await
            .map_err(FaObsrveError::Query)
        };
        futures_util::try_join!(council_fut, tc_fut)?
    };

    let council_authorities = decode_or_empty("council", council_row);
    let technical_committee_authorities =
        decode_or_empty("technical_committee", technical_committee_row);

    let payload = FederatedAuthorityData {
        council_authorities,
        technical_committee_authorities,
        mc_block_hash,
    };

    Ok(payload.encode())
}

/// Decode a single governance body's UTxO datum into `AuthoritiesData`,
/// or produce an empty fallback. Matches mn2's log-and-continue policy.
fn decode_or_empty(body_label: &str, row: Option<GovernanceBodyUtxoRow>) -> AuthoritiesData {
    match row {
        None => {
            eprintln!(
                "faobsrve: no UTxO found for {body_label}; producing empty authorities list"
            );
            AuthoritiesData { authorities: Vec::new(), round: 0 }
        }
        Some(row) => match decode_governance_datum(&row.full_datum) {
            Ok(data) => data,
            Err(e) => {
                eprintln!(
                    "faobsrve: failed to decode {body_label} datum at block {}: {e}; producing empty authorities list",
                    row.block_number
                );
                AuthoritiesData { authorities: Vec::new(), round: 0 }
            }
        },
    }
}

/// Error type for governance-datum decoding. Intentionally a wrapper
/// around a free-form string — the upstream decoder produces string
/// errors itself (`Box<dyn Error>`), and smoldot logs them rather than
/// acting on specific cases.
#[derive(Debug, derive_more::Display)]
pub struct GovernanceDatumError(pub String);

/// Decode a `VersionedMultisig` PlutusData JSON blob into our
/// `AuthoritiesData` SCALE type. Mirrors
/// `mn2/.../data_source/federated_authority_observation.rs:148`.
///
/// Expected shape (documented by upstream):
///   [
///     [total_signers: Int, members_map: Map<CborBytes(32), [Sr25519PubKey(32)]>],
///     logic_round: Int
///   ]
///
/// The map keys are 32-byte CBOR-wrapped Cardano pubkey hashes; the
/// leading 4 bytes are the CBOR tag prefix, so we strip them to get the
/// 28-byte `PolicyId`. Map values hold `Sr25519PubKey` (32 bytes) as a
/// single-element `PlutusMapValues`.
pub fn decode_governance_datum(
    datum_json: &serde_json::Value,
) -> Result<AuthoritiesData, GovernanceDatumError> {
    let json_string = datum_json.to_string();
    let plutus =
        csl::PlutusData::from_json(&json_string, csl::PlutusDatumSchema::DetailedSchema)
            .map_err(|e| GovernanceDatumError(format!("from_json: {e}")))?;

    let outer = plutus
        .as_list()
        .ok_or_else(|| GovernanceDatumError("expected VersionedMultisig to be a @list".into()))?;
    if outer.len() < 2 {
        return Err(GovernanceDatumError(format!(
            "VersionedMultisig list has {} elements, expected >= 2",
            outer.len()
        )));
    }

    let data_field = outer.get(0);
    let round_field = outer.get(1);

    let data_list = data_field.as_list().ok_or_else(|| {
        GovernanceDatumError("expected 'data' (Multisig) field to be a list".into())
    })?;
    if data_list.len() < 2 {
        return Err(GovernanceDatumError(format!(
            "Multisig list has {} elements, expected >= 2",
            data_list.len()
        )));
    }

    let round_big = round_field
        .as_integer()
        .ok_or_else(|| GovernanceDatumError("logic_round not an integer".into()))?;
    let round_big_num = round_big
        .as_u64()
        .ok_or_else(|| GovernanceDatumError("logic_round negative or > u64::MAX".into()))?;
    let round_u64: u64 = round_big_num.into();
    let round = u8::try_from(round_u64)
        .map_err(|_| GovernanceDatumError("logic_round does not fit in u8".into()))?;

    // members_map is at data_list[1]; data_list[0] is total_signers.
    let members_data = data_list.get(1);
    let members_map = members_data
        .as_map()
        .ok_or_else(|| GovernanceDatumError("members field not a map".into()))?;

    let keys = members_map.keys();
    let mut authorities: Vec<(AuthorityMemberPublicKey, PolicyId)> = Vec::new();
    for i in 0..keys.len() {
        let key = keys.get(i);
        let key_bytes = match key.as_bytes() {
            Some(b) => b,
            None => {
                eprintln!("faobsrve: skipping non-bytes map key at index {i}");
                continue;
            }
        };
        if key_bytes.len() != 32 {
            return Err(GovernanceDatumError(format!(
                "Cardano pubkey hash expected 32 bytes, got {}",
                key_bytes.len()
            )));
        }
        let mut mainchain_bytes = [0u8; 28];
        mainchain_bytes.copy_from_slice(&key_bytes[4..32]);
        let mainchain_member = PolicyId(mainchain_bytes);

        let values = match members_map.get(&key) {
            Some(v) => v,
            None => continue,
        };
        let value_data = match values.get(0) {
            Some(v) => v,
            None => {
                eprintln!("faobsrve: skipping empty map value at index {i}");
                continue;
            }
        };
        let sr25519_bytes = match value_data.as_bytes() {
            Some(b) => b,
            None => {
                eprintln!("faobsrve: skipping non-bytes map value at index {i}");
                continue;
            }
        };
        if sr25519_bytes.len() != 32 {
            return Err(GovernanceDatumError(format!(
                "Sr25519 pubkey expected 32 bytes, got {}",
                sr25519_bytes.len()
            )));
        }

        authorities.push((AuthorityMemberPublicKey(sr25519_bytes), mainchain_member));
    }

    Ok(AuthoritiesData { authorities, round })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decode_or_empty_on_none_is_empty() {
        let empty = decode_or_empty("council", None);
        assert!(empty.authorities.is_empty());
        assert_eq!(empty.round, 0);
    }

    // Real Plutus-datum JSON fixtures for governance UTxOs are part of
    // CA-3's live-DB test suite (not yet captured — see
    // `full-node/tests/fixtures/cardano-inherents/README.md`). Until then
    // the decode path is only exercised indirectly by CA-0's SCALE
    // round-trip tests on `FederatedAuthorityData`.
}
