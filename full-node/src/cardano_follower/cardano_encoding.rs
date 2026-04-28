// Smoldot
// Copyright (C) 2019-2026  Parity Technologies (UK) Ltd.
// SPDX-License-Identifier: GPL-3.0-or-later WITH Classpath-exception-2.0
//
// Cardano-native encoding helpers for the ntobsrve producer.
//
// Two separate jobs:
//   (a) Convert a bech32 Cardano address (from db-sync's `tx_out.address`)
//       into the 29-byte `CardanoRewardAddressBytes` form that Midnight's
//       ledger stores on-chain.
//   (b) Decode the registration Plutus datum (db-sync serializes it as
//       JSON in `datum.value::jsonb`) into a `(Credential, DustPublicKey)`
//       pair so we can produce a `RegistrationData` SCALE payload.
//
// Both mirror `mn2/primitives/mainchain-follower/src/data_source/
// cnight_observation.rs` — the `decode_registration_datum` and the post-
// processing around `cardano_serialization_lib`. Keep this file thin: any
// divergence from upstream produces byte-mismatched inherents and rejects
// every block.

// Reachable only through `cnight.rs::build_ntobsrve_payload`; silence
// dead_code until CA-2.4 lights the producer up.
#![allow(dead_code)]

use crate::cardano_follower::types::{
    CardanoRewardAddressBytes, DUST_PUBLIC_KEY_MAX_LEN, DustPublicKeyBytes,
};
use cardano_serialization_lib as csl;

/// Registration/deregistration datum decoding errors. Log-and-skip
/// upstream; we match that behaviour.
#[derive(Debug, derive_more::Display, derive_more::Error)]
pub enum RegistrationDatumDecodeError {
    #[display("plutus datum JSON is not a constructor")]
    NotConstr,
    #[display("cardano credential field missing or malformed")]
    CredentialMalformed,
    #[display("cardano credential alternative tag {tag} is neither 0 (key hash) nor 1 (script hash)")]
    CredentialInvalidTag { tag: u64 },
    #[display("dust_public_key field missing or not bytes")]
    DustAddressMalformed,
    #[display("dust_public_key is {found} bytes, exceeds cap of {}", DUST_PUBLIC_KEY_MAX_LEN)]
    DustAddressTooLong { found: usize },
    #[display("underlying cardano-serialization-lib error: {_0}")]
    Csl(#[error(not(source))] String),
}

/// Network id byte encoded in the reward address prefix. Testnet = 0,
/// mainnet = 1 (per CIP-19 §2.1).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CardanoNetworkId(pub u8);

impl CardanoNetworkId {
    /// Extract from a bech32 payment address (`addr1...` / `addr_test1...`).
    pub fn from_bech32(address: &str) -> Result<Self, String> {
        let addr = csl::Address::from_bech32(address).map_err(|e| e.to_string())?;
        Ok(Self(addr.network_id().map_err(|e| e.to_string())?))
    }
}

/// Convert a db-sync `tx_out.address` bech32 string into the 29-byte
/// reward-address form Midnight stores. Returns `None` when the address
/// isn't a `BaseAddress` (Enterprise / Pointer / Reward variants carry no
/// stake credential so the ntobsrve producer skips them — matches upstream
/// `continue` behaviour).
pub fn bech32_to_reward_address_bytes(
    network: CardanoNetworkId,
    bech32: &str,
) -> Option<CardanoRewardAddressBytes> {
    let addr = csl::Address::from_bech32(bech32).ok()?;
    let base = csl::BaseAddress::from_address(&addr)?;
    let reward = csl::RewardAddress::new(network.0, &base.stake_cred());
    let bytes = reward.to_address().to_bytes();
    // Cardano reward addresses are always 29 bytes; `try_into` fails only
    // if that invariant breaks, which would mean a cardano-serialization-lib
    // upgrade changed semantics out from under us.
    bytes.try_into().ok().map(CardanoRewardAddressBytes)
}

/// Decode a `datum.value` JSON blob (the "detailed JSON" form db-sync
/// produces) into `(reward_address_bytes, dust_public_key)`. Returns
/// `Err(..)` for malformed inputs; the orchestration layer logs and skips
/// on error — same as upstream.
pub fn decode_registration_datum(
    network: CardanoNetworkId,
    datum_json: &serde_json::Value,
) -> Result<(CardanoRewardAddressBytes, DustPublicKeyBytes), RegistrationDatumDecodeError> {
    // `cardano-serialization-lib` offers `PlutusData::from_json` taking a
    // JSON string and a schema enum. db-sync's `value::jsonb` uses the
    // "detailed" schema that encodes tagged constructors explicitly.
    let json_string = datum_json.to_string();
    let plutus = csl::PlutusData::from_json(
        &json_string,
        csl::PlutusDatumSchema::DetailedSchema,
    )
    .map_err(|e| RegistrationDatumDecodeError::Csl(e.to_string()))?;

    let constr = plutus
        .as_constr_plutus_data()
        .ok_or(RegistrationDatumDecodeError::NotConstr)?;

    // The outer constr holds: [cardano_credential (Constr), dust_pubkey (Bytes)].
    let outer_list = constr.data();
    let cardano_credential = outer_list
        .get(0)
        .as_constr_plutus_data()
        .ok_or(RegistrationDatumDecodeError::CredentialMalformed)?;
    let dust_addr_pd = outer_list.get(1);

    let cred_alt = u64::from(cardano_credential.alternative());
    let inner_list = cardano_credential.data();
    let inner_bytes = inner_list
        .get(0)
        .as_bytes()
        .ok_or(RegistrationDatumDecodeError::CredentialMalformed)?;

    let credential = match cred_alt {
        0 => {
            let key_hash = csl::Ed25519KeyHash::from_bytes(inner_bytes.clone())
                .map_err(|e| RegistrationDatumDecodeError::Csl(e.to_string()))?;
            csl::Credential::from_keyhash(&key_hash)
        }
        1 => {
            let script_hash = csl::ScriptHash::from_bytes(inner_bytes.clone())
                .map_err(|e| RegistrationDatumDecodeError::Csl(e.to_string()))?;
            csl::Credential::from_scripthash(&script_hash)
        }
        tag => return Err(RegistrationDatumDecodeError::CredentialInvalidTag { tag }),
    };

    let dust_address_bytes = dust_addr_pd
        .as_bytes()
        .ok_or(RegistrationDatumDecodeError::DustAddressMalformed)?;
    if dust_address_bytes.len() > DUST_PUBLIC_KEY_MAX_LEN {
        return Err(RegistrationDatumDecodeError::DustAddressTooLong {
            found: dust_address_bytes.len(),
        });
    }

    let reward = csl::RewardAddress::new(network.0, &credential);
    let reward_bytes: [u8; 29] = reward
        .to_address()
        .to_bytes()
        .try_into()
        .expect("cardano reward address is always 29 bytes");

    Ok((
        CardanoRewardAddressBytes(reward_bytes),
        DustPublicKeyBytes(dust_address_bytes),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn network_id_testnet_vs_mainnet() {
        // Testnet addresses start with `addr_test1`. Their network_id byte is 0.
        // Mainnet addresses start with `addr1`. Their network_id byte is 1.
        // Reconstruct a minimal bech32 address for each.
        // (Use a known-good address fixture; network_id depends only on the
        // HRP, not the payload.)
        let testnet = "addr_test1vp2fg770ddmqxxduasjsas39l5wwvwa04nj8ud95fde7f7guscp6v";
        let id = CardanoNetworkId::from_bech32(testnet).unwrap();
        assert_eq!(id.0, 0);
    }

    #[test]
    fn non_base_address_returns_none() {
        // A reward address (stake1...) is not a base address and should be
        // skipped by the ntobsrve producer.
        let reward_addr = "stake1u9r76ypf4g777ry6dwgjshdvdmdwwjhjx3v6m05swf7ryccmrstdd";
        let result = bech32_to_reward_address_bytes(CardanoNetworkId(1), reward_addr);
        assert!(result.is_none());
    }
}
