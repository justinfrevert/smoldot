// Smoldot
// Copyright (C) 2019-2026  Parity Technologies (UK) Ltd.
// SPDX-License-Identifier: GPL-3.0-or-later WITH Classpath-exception-2.0
//
// Configuration for the Cardano db-sync follower: addresses and policy IDs
// the Midnight chain's `ntobsrve` and `faobsrve` inherents need in order to
// know which Cardano UTxOs are relevant.
//
// Upstream source of truth: `mn2/primitives/cnight-observation/src/lib.rs::CNightAddresses`
// and `mn2/primitives/federated-authority-observation/src/lib.rs::
// FederatedAuthorityObservationConfig`. Field names and JSON shapes mirror
// those types so that mn2's own `ariadne.json` / `chain-params.json` files
// can be passed through unchanged.

// Only consumed once the follower is wired into the block-import path
// (CA-2.4); suppress dead_code for the transitional state.
#![allow(dead_code)]

use serde::{Deserialize, Serialize};
use std::{fs, io, path::Path};

/// Top-level Cardano-observation config holding both `ntobsrve` and
/// `faobsrve` sections. Loaded from a single JSON file passed via
/// `--cardano-cnight-config-path` (name kept for CLI compat; effectively
/// this is "the Cardano side config file"). Both sub-sections are
/// required — a Midnight chain always produces both inherents.
///
/// Expected JSON shape:
/// ```json
/// {
///   "cnight": { "mapping_validator_address": "...", ... },
///   "federated_authority": {
///     "council_address": "...",
///     "council_policy_id": "...",
///     "technical_committee_address": "...",
///     "technical_committee_policy_id": "..."
///   }
/// }
/// ```
#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct CardanoFollowerConfig {
    pub cnight: CNightConfig,
    pub federated_authority: FederatedAuthorityConfig,
}

impl CardanoFollowerConfig {
    /// Load + validate from a JSON file.
    pub fn load(path: &Path) -> Result<Self, CNightConfigLoadError> {
        let contents = fs::read(path).map_err(CNightConfigLoadError::Io)?;
        let parsed: Self =
            serde_json::from_slice(&contents).map_err(CNightConfigLoadError::Json)?;
        parsed.cnight.validate()?;
        Ok(parsed)
    }
}

/// Federated-authority-observation section of the Cardano follower config.
/// Mirrors the subset of `FederatedAuthorityObservationConfig` (upstream in
/// `mn2/primitives/federated-authority-observation/src/lib.rs:253`) that we
/// actually need for SQL queries: address + policy_id per governance body.
/// The `members` / `members_mainchain` genesis fields are deliberately
/// dropped — smoldot is a reader, not a producer, and those fields only
/// matter at genesis.
#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct FederatedAuthorityConfig {
    /// Council governance body's Cardano script address (Bech32).
    pub council_address: String,

    /// Council native-asset policy id (28 bytes, hex without `0x` prefix).
    #[serde(with = "hex")]
    pub council_policy_id: [u8; 28],

    /// Technical Committee governance body's Cardano script address.
    pub technical_committee_address: String,

    /// Technical Committee native-asset policy id (28 bytes).
    #[serde(with = "hex")]
    pub technical_committee_policy_id: [u8; 28],
}

/// Deserializable form of `CNightAddresses`. Stored on disk as JSON; loaded
/// once at startup. Validation (length checks, bech32 round-trip) happens
/// downstream during the first SQL query batch so that operators see
/// invalid configs via a clear error, not a mysterious empty inherent.
#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct CNightConfig {
    /// Bech32 Shelley address that mints auth tokens registering beneficiary
    /// cNIGHT recipients. Queries filter `tx_out.address = <this>`.
    pub mapping_validator_address: String,

    /// ASCII asset name of the auth token. Max 32 bytes.
    pub auth_token_asset_name: String,

    /// 28-byte hex-encoded policy id of the cNIGHT native token (no `0x`
    /// prefix, mirroring the mn2 JSON convention).
    #[serde(with = "hex")]
    pub cnight_policy_id: [u8; 28],

    /// ASCII asset name of the cNIGHT token. Max 32 bytes.
    pub cnight_asset_name: String,
}

/// Errors raised while loading the config file.
#[derive(Debug, derive_more::Display, derive_more::Error)]
pub enum CNightConfigLoadError {
    #[display("failed to read cNight config file: {_0}")]
    Io(io::Error),
    #[display("failed to parse cNight config JSON: {_0}")]
    Json(serde_json::Error),
    #[display(
        "auth_token_asset_name is {found} bytes; Cardano's asset-name limit is 32"
    )]
    AuthTokenAssetNameTooLong { found: usize },
    #[display(
        "cnight_asset_name is {found} bytes; Cardano's asset-name limit is 32"
    )]
    CNightAssetNameTooLong { found: usize },
}

impl CNightConfig {
    /// Load + validate the JSON config file. Fails fast on a malformed
    /// file so the node never starts with partial config.
    pub fn load(path: &Path) -> Result<Self, CNightConfigLoadError> {
        let contents = fs::read(path).map_err(CNightConfigLoadError::Io)?;
        let parsed: Self =
            serde_json::from_slice(&contents).map_err(CNightConfigLoadError::Json)?;
        parsed.validate()?;
        Ok(parsed)
    }

    fn validate(&self) -> Result<(), CNightConfigLoadError> {
        if self.auth_token_asset_name.len() > 32 {
            return Err(CNightConfigLoadError::AuthTokenAssetNameTooLong {
                found: self.auth_token_asset_name.len(),
            });
        }
        if self.cnight_asset_name.len() > 32 {
            return Err(CNightConfigLoadError::CNightAssetNameTooLong {
                found: self.cnight_asset_name.len(),
            });
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    fn write_tmp(json: &str) -> tempfile::NamedTempFile {
        let mut f = tempfile::NamedTempFile::new().unwrap();
        f.write_all(json.as_bytes()).unwrap();
        f
    }

    // Canonical valid JSON fixture used by the tests below.
    const VALID_CONFIG_JSON: &str = r#"{
        "cnight": {
            "mapping_validator_address": "addr_test1wqg3zyg3zyg3zyg3zyg3zyg3zyg3zyg3zyg3zyg3zyg3zyg0tyy26",
            "auth_token_asset_name": "cNightAuth",
            "cnight_policy_id": "11223344556677889900112233445566778899001122334455667788",
            "cnight_asset_name": "cNIGHT"
        },
        "federated_authority": {
            "council_address": "addr_test1wq9vzd4q9vzd4q9vzd4q9vzd4q9vzd4q9vzd4q9vzd4q9vzd4q9vzrkfxyl",
            "council_policy_id": "aabbccddeeff00112233445566778899aabbccddeeff001122334455",
            "technical_committee_address": "addr_test1wrdeadbeefdeadbeefdeadbeefdeadbeefdeadbeefdeadbeefdsdqj7n0",
            "technical_committee_policy_id": "1122334455667788990011223344556677889900112233445566bbbb"
        }
    }"#;

    #[test]
    fn parses_valid_config() {
        let f = write_tmp(VALID_CONFIG_JSON);
        let c = CardanoFollowerConfig::load(f.path()).unwrap();
        assert_eq!(c.cnight.auth_token_asset_name, "cNightAuth");
        assert_eq!(c.cnight.cnight_policy_id.len(), 28);
        assert_eq!(c.federated_authority.council_policy_id.len(), 28);
        assert_eq!(
            c.federated_authority.technical_committee_policy_id.len(),
            28
        );
    }

    #[test]
    fn rejects_oversized_asset_name() {
        let long = "x".repeat(33);
        // Only the cnight asset name is the problem; other fields valid.
        let json = format!(
            r#"{{
                "cnight": {{
                    "mapping_validator_address": "addr_test1wqg3zyg3zyg3zyg3zyg3zyg3zyg3zyg3zyg3zyg3zyg3zyg0tyy26",
                    "auth_token_asset_name": "{long}",
                    "cnight_policy_id": "11223344556677889900112233445566778899001122334455667788",
                    "cnight_asset_name": "cNIGHT"
                }},
                "federated_authority": {{
                    "council_address": "addr_test1wq9vzd4q9vzd4q9vzd4q9vzd4q9vzd4q9vzd4q9vzd4q9vzd4q9vzrkfxyl",
                    "council_policy_id": "aabbccddeeff00112233445566778899aabbccddeeff001122334455",
                    "technical_committee_address": "addr_test1wrdeadbeefdeadbeefdeadbeefdeadbeefdeadbeefdeadbeefdsdqj7n0",
                    "technical_committee_policy_id": "1122334455667788990011223344556677889900112233445566bbbb"
                }}
            }}"#,
        );
        let f = write_tmp(&json);
        let err = CardanoFollowerConfig::load(f.path()).unwrap_err();
        assert!(matches!(err, CNightConfigLoadError::AuthTokenAssetNameTooLong { found: 33 }));
    }

    #[test]
    fn rejects_bad_policy_id_length() {
        // council_policy_id only 6 hex chars -> serde hex deserializer fails
        // with a plain JSON error; the validator never runs.
        let json = r#"{
            "cnight": {
                "mapping_validator_address": "addr_test1wqg3zyg3zyg3zyg3zyg3zyg3zyg3zyg3zyg3zyg3zyg3zyg0tyy26",
                "auth_token_asset_name": "cNightAuth",
                "cnight_policy_id": "11223344556677889900112233445566778899001122334455667788",
                "cnight_asset_name": "cNIGHT"
            },
            "federated_authority": {
                "council_address": "addr_test1w...",
                "council_policy_id": "aabbcc",
                "technical_committee_address": "addr_test1w...",
                "technical_committee_policy_id": "1122334455667788990011223344556677889900112233445566bbbb"
            }
        }"#;
        let f = write_tmp(json);
        let err = CardanoFollowerConfig::load(f.path()).unwrap_err();
        assert!(matches!(err, CNightConfigLoadError::Json(_)));
    }
}
