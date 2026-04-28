// Smoldot
// Copyright (C) 2019-2026  Parity Technologies (UK) Ltd.
// SPDX-License-Identifier: GPL-3.0-or-later WITH Classpath-exception-2.0
//
// Payload types for the two Cardano-sourced Midnight inherents:
//
//   * `ntobsrve` — native-token observation; the Midnight ledger consumes it
//     to track cNIGHT mints, spends, and beneficiary registrations.
//   * `faobsrve` — federated-authority observation; the Midnight governance
//     pallet consumes it to track council / technical-committee membership.
//
// Field order and SCALE variant indices in this file MUST match the upstream
// definitions exactly. State roots diverge at the first byte difference, and
// there is no graceful recovery — every block past the disagreement would be
// rejected. The upstream sources of truth are:
//
//   * `mn2/primitives/cnight-observation/src/lib.rs`
//   * `mn2/primitives/federated-authority-observation/src/lib.rs`
//   * `mn2/partner-chains/toolkit/sidechain/domain/src/lib.rs`
//     (for `McBlockHash`, `McTxHash`, `PolicyId`)
//
// Before editing any field here, diff against the upstream files and run
// the round-trip test suite (`cargo test -p smoldot-full-node
// cardano_follower::types`) to confirm no fixture regresses.

// Every item in this module becomes consumed in Phase CA-1 (connection +
// cursor) and CA-2/CA-3 (query impls). Until then the types are only used
// by the round-trip tests, so dead-code lints from the non-test cfg fire
// for the whole module. Silence them at module scope rather than peppering
// each item.
#![allow(dead_code)]

use parity_scale_codec::{Decode, Encode, Error as CodecError};

/// `[u8; 32]` block-hash newtype used on the Cardano side. Mirrors
/// `sidechain_domain::McBlockHash`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Encode, Decode)]
pub struct McBlockHash(pub [u8; 32]);

/// `[u8; 32]` tx-hash newtype. Mirrors `sidechain_domain::McTxHash`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Encode, Decode)]
pub struct McTxHash(pub [u8; 32]);

/// `[u8; 28]` asset-policy identifier. Mirrors `sidechain_domain::PolicyId`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Encode, Decode)]
pub struct PolicyId(pub [u8; 28]);

/// Cardano reward address in its 29-byte binary form (network-tag byte +
/// 28-byte hash). Always exactly 29 bytes on the wire.
pub const CARDANO_REWARD_ADDRESS_LENGTH: usize = 29;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Encode, Decode)]
pub struct CardanoRewardAddressBytes(pub [u8; CARDANO_REWARD_ADDRESS_LENGTH]);

/// Dust public key, encoded as a plain `Vec<u8>` on the wire so its SCALE
/// layout matches upstream's `BoundedVec<u8, ConstU32<33>>` byte-for-byte
/// (`BoundedVec` encodes identically to `Vec`). The 33-byte cap is enforced
/// at decode time.
pub const DUST_PUBLIC_KEY_MAX_LEN: usize = 33;

#[derive(Clone, Debug, Default, PartialEq, Eq, Encode)]
pub struct DustPublicKeyBytes(pub Vec<u8>);

impl Decode for DustPublicKeyBytes {
    fn decode<I: parity_scale_codec::Input>(input: &mut I) -> Result<Self, CodecError> {
        let bytes = <Vec<u8> as Decode>::decode(input)?;
        if bytes.len() > DUST_PUBLIC_KEY_MAX_LEN {
            return Err("DustPublicKeyBytes exceeds 33-byte cap".into());
        }
        Ok(Self(bytes))
    }
}

/// i64 millisecond Unix timestamp. Upstream signedness is intentional: the
/// Cardano db-sync schema exposes `chrono::DateTime<Utc>::timestamp_millis()`
/// which can in principle go negative.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Encode, Decode)]
pub struct TimestampUnixMillis(pub i64);

/// `u16` UTxO output-index newtype.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Encode, Decode)]
pub struct UtxoIndexInTx(pub u16);

/// Cursor pointing at a position in the Cardano chain. Carried inside every
/// `ntobsrve` payload as `next_cardano_position`.
///
/// Field order matches `mn2/primitives/cnight-observation/src/lib.rs:145`.
/// `PartialOrd`/`Ord` is manual (block_number first, then tx_index) to
/// mirror upstream's comparison semantics — reorder and the ntobsrve
/// truncation logic starts producing the wrong "next cursor" value.
#[derive(Clone, Debug, Default, PartialEq, Eq, Encode, Decode)]
pub struct CardanoPosition {
    pub block_hash: McBlockHash,
    pub block_number: u32,
    pub block_timestamp: TimestampUnixMillis,
    pub tx_index_in_block: u32,
}

impl PartialOrd for CardanoPosition {
    fn partial_cmp(&self, other: &Self) -> Option<core::cmp::Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for CardanoPosition {
    fn cmp(&self, other: &Self) -> core::cmp::Ordering {
        self.block_number
            .cmp(&other.block_number)
            .then(self.tx_index_in_block.cmp(&other.tx_index_in_block))
    }
}

impl CardanoPosition {
    /// Advance the cursor to the next transaction slot in the same block.
    /// Used by the ntobsrve producer when it has consumed up through
    /// `(block_number, tx_index)` and wants to express "next query should
    /// start at the following transaction". Mirrors upstream
    /// `CardanoPosition::increment`.
    pub fn increment(mut self) -> Self {
        self.tx_index_in_block = self.tx_index_in_block.saturating_add(1);
        self
    }
}

// -------------------------------------------------------------------------
// ntobsrve payload
// -------------------------------------------------------------------------

/// Inherent identifier for native-token observation. See
/// `mn2/primitives/cnight-observation/src/lib.rs:209`.
pub const NTOBSRVE_INHERENT_IDENTIFIER: [u8; 8] = *b"ntobsrve";

/// Root payload type for the `ntobsrve` inherent. Field order mirrors
/// upstream `MidnightObservationTokenMovement`.
#[derive(Clone, Debug, PartialEq, Eq, Encode, Decode)]
pub struct MidnightObservationTokenMovement {
    pub utxos: Vec<ObservedUtxo>,
    pub next_cardano_position: CardanoPosition,
}

#[derive(Clone, Debug, PartialEq, Eq, Encode, Decode)]
pub struct ObservedUtxo {
    pub header: ObservedUtxoHeader,
    pub data: ObservedUtxoData,
}

// Ordering is determined entirely by the header's `tx_position`. Same as
// upstream — two UTxOs from the same transaction are considered equal for
// sorting purposes (we're not trying to preserve source-order within a
// tx), and inter-tx order follows `(block_number, tx_index)`.
impl PartialOrd for ObservedUtxo {
    fn partial_cmp(&self, other: &Self) -> Option<core::cmp::Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for ObservedUtxo {
    fn cmp(&self, other: &Self) -> core::cmp::Ordering {
        self.header.tx_position.cmp(&other.header.tx_position)
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Encode, Decode)]
pub struct ObservedUtxoHeader {
    pub tx_position: CardanoPosition,
    pub tx_hash: McTxHash,
    pub utxo_tx_hash: McTxHash,
    pub utxo_index: UtxoIndexInTx,
}

/// `ObservedUtxoData` uses explicit SCALE variant indices starting at 2.
/// **Do not reorder.** The indices are serialized on the wire; changing
/// them breaks state-root compatibility with every other Midnight node.
#[derive(Clone, Debug, PartialEq, Eq, Encode, Decode)]
pub enum ObservedUtxoData {
    #[codec(index = 2)]
    Registration(RegistrationData),
    #[codec(index = 3)]
    Deregistration(DeregistrationData),
    #[codec(index = 4)]
    AssetCreate(CreateData),
    #[codec(index = 5)]
    AssetSpend(SpendData),
}

#[derive(Clone, Debug, PartialEq, Eq, Encode, Decode)]
pub struct RegistrationData {
    pub cardano_reward_address: CardanoRewardAddressBytes,
    pub dust_public_key: DustPublicKeyBytes,
}

#[derive(Clone, Debug, PartialEq, Eq, Encode, Decode)]
pub struct DeregistrationData {
    pub cardano_reward_address: CardanoRewardAddressBytes,
    pub dust_public_key: DustPublicKeyBytes,
}

#[derive(Clone, Debug, PartialEq, Eq, Encode, Decode)]
pub struct CreateData {
    pub value: u128,
    pub owner: CardanoRewardAddressBytes,
    pub utxo_tx_hash: McTxHash,
    pub utxo_tx_index: u16,
}

#[derive(Clone, Debug, PartialEq, Eq, Encode, Decode)]
pub struct SpendData {
    pub value: u128,
    pub owner: CardanoRewardAddressBytes,
    pub utxo_tx_hash: McTxHash,
    pub utxo_tx_index: u16,
    pub spending_tx_hash: McTxHash,
}

// -------------------------------------------------------------------------
// faobsrve payload
// -------------------------------------------------------------------------

/// Inherent identifier for federated-authority observation. See
/// `mn2/primitives/federated-authority-observation/src/lib.rs:27`.
pub const FAOBSRVE_INHERENT_IDENTIFIER: [u8; 8] = *b"faobsrve";

/// Alias for a mainchain member identifier (28-byte policy id). Upstream
/// uses `type MainchainMember = PolicyId`.
pub type MainchainMember = PolicyId;

/// Encoded as a plain `Vec<u8>`; upstream type is
/// `AuthorityMemberPublicKey(Vec<u8>)`. Not a fixed length because upstream
/// keeps the door open to non-sr25519 keys in the future.
#[derive(Clone, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Encode, Decode)]
pub struct AuthorityMemberPublicKey(pub Vec<u8>);

#[derive(Clone, Debug, PartialEq, Eq, Encode, Decode)]
pub struct AuthoritiesData {
    pub authorities: Vec<(AuthorityMemberPublicKey, MainchainMember)>,
    pub round: u8,
}

/// Root payload type for the `faobsrve` inherent. Mirrors upstream
/// `FederatedAuthorityData`.
#[derive(Clone, Debug, PartialEq, Eq, Encode, Decode)]
pub struct FederatedAuthorityData {
    pub council_authorities: AuthoritiesData,
    pub technical_committee_authorities: AuthoritiesData,
    pub mc_block_hash: McBlockHash,
}

// -------------------------------------------------------------------------
// Convenience entry points for the inherent provider path.
// -------------------------------------------------------------------------

/// Encode the `ntobsrve` payload to SCALE bytes. Wraps `Encode::encode` so
/// callers don't need to import the trait.
pub fn encode_ntobsrve(value: &MidnightObservationTokenMovement) -> Vec<u8> {
    value.encode()
}

/// Encode the `faobsrve` payload to SCALE bytes.
pub fn encode_faobsrve(value: &FederatedAuthorityData) -> Vec<u8> {
    value.encode()
}

// -------------------------------------------------------------------------
// Tests
// -------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    /// Round-trip a value through SCALE and assert equality. Used by the
    /// fixture tests to double-check that decode∘encode is the identity.
    fn roundtrip<T: Encode + Decode + PartialEq + std::fmt::Debug>(value: T) {
        let bytes = value.encode();
        let decoded = T::decode(&mut &bytes[..]).expect("roundtrip decode");
        assert_eq!(value, decoded, "roundtrip mismatch");
    }

    #[test]
    fn cardano_position_roundtrip() {
        roundtrip(CardanoPosition {
            block_hash: McBlockHash([7u8; 32]),
            block_number: 12345,
            block_timestamp: TimestampUnixMillis(1_700_000_000_000),
            tx_index_in_block: 2,
        });
    }

    #[test]
    fn observed_utxo_variant_indices_stable() {
        // Variant tag must be 2/3/4/5 respectively. Compare the first byte
        // of each encoded payload.
        let reg = ObservedUtxoData::Registration(RegistrationData {
            cardano_reward_address: CardanoRewardAddressBytes([0; 29]),
            dust_public_key: DustPublicKeyBytes(vec![]),
        });
        assert_eq!(reg.encode()[0], 2);

        let dereg = ObservedUtxoData::Deregistration(DeregistrationData {
            cardano_reward_address: CardanoRewardAddressBytes([0; 29]),
            dust_public_key: DustPublicKeyBytes(vec![]),
        });
        assert_eq!(dereg.encode()[0], 3);

        let create = ObservedUtxoData::AssetCreate(CreateData {
            value: 0,
            owner: CardanoRewardAddressBytes([0; 29]),
            utxo_tx_hash: McTxHash([0; 32]),
            utxo_tx_index: 0,
        });
        assert_eq!(create.encode()[0], 4);

        let spend = ObservedUtxoData::AssetSpend(SpendData {
            value: 0,
            owner: CardanoRewardAddressBytes([0; 29]),
            utxo_tx_hash: McTxHash([0; 32]),
            utxo_tx_index: 0,
            spending_tx_hash: McTxHash([0; 32]),
        });
        assert_eq!(spend.encode()[0], 5);
    }

    #[test]
    fn dust_public_key_rejects_oversized_input() {
        // Encode a 34-byte payload as a `Vec<u8>` (SCALE-compact length + 34
        // bytes), then decode it as `DustPublicKeyBytes`. Should error.
        let oversized = vec![0u8; DUST_PUBLIC_KEY_MAX_LEN + 1];
        let wire = oversized.encode();
        let err = DustPublicKeyBytes::decode(&mut &wire[..]).unwrap_err();
        assert!(err.to_string().contains("33-byte cap"), "got: {err}");
    }

    #[test]
    fn dust_public_key_accepts_at_cap() {
        let at_cap = vec![0u8; DUST_PUBLIC_KEY_MAX_LEN];
        roundtrip(DustPublicKeyBytes(at_cap));
    }

    #[test]
    fn empty_ntobsrve_roundtrip() {
        // Empty utxos vec + default cursor. This is the minimum viable
        // payload and must encode/decode cleanly.
        let payload = MidnightObservationTokenMovement {
            utxos: vec![],
            next_cardano_position: CardanoPosition::default(),
        };
        roundtrip(payload);
    }

    #[test]
    fn populated_ntobsrve_roundtrip() {
        let cursor = CardanoPosition {
            block_hash: McBlockHash([0xab; 32]),
            block_number: 42,
            block_timestamp: TimestampUnixMillis(1_700_000_000_000),
            tx_index_in_block: 7,
        };
        let utxo = ObservedUtxo {
            header: ObservedUtxoHeader {
                tx_position: cursor.clone(),
                tx_hash: McTxHash([0x11; 32]),
                utxo_tx_hash: McTxHash([0x22; 32]),
                utxo_index: UtxoIndexInTx(3),
            },
            data: ObservedUtxoData::AssetCreate(CreateData {
                value: 1_000_000_000u128,
                owner: CardanoRewardAddressBytes([0xcd; 29]),
                utxo_tx_hash: McTxHash([0x22; 32]),
                utxo_tx_index: 3,
            }),
        };
        roundtrip(MidnightObservationTokenMovement {
            utxos: vec![utxo],
            next_cardano_position: cursor,
        });
    }

    #[test]
    fn empty_faobsrve_roundtrip() {
        roundtrip(FederatedAuthorityData {
            council_authorities: AuthoritiesData { authorities: vec![], round: 0 },
            technical_committee_authorities: AuthoritiesData { authorities: vec![], round: 0 },
            mc_block_hash: McBlockHash::default(),
        });
    }

    #[test]
    fn populated_faobsrve_roundtrip() {
        let council = AuthoritiesData {
            authorities: vec![(
                AuthorityMemberPublicKey(vec![0x01, 0x02, 0x03, 0x04]),
                PolicyId([0xaa; 28]),
            )],
            round: 1,
        };
        let technical_committee = AuthoritiesData {
            authorities: vec![
                (
                    AuthorityMemberPublicKey(vec![0x05; 32]),
                    PolicyId([0xbb; 28]),
                ),
                (
                    AuthorityMemberPublicKey(vec![0x06; 32]),
                    PolicyId([0xcc; 28]),
                ),
            ],
            round: 2,
        };
        roundtrip(FederatedAuthorityData {
            council_authorities: council,
            technical_committee_authorities: technical_committee,
            mc_block_hash: McBlockHash([0xff; 32]),
        });
    }

    /// Sanity: the identifiers are exactly 8 bytes and match the upstream
    /// ASCII strings. The runtime looks up inherents by these bytes, so a
    /// typo here is undetectable without a live `check_inherents` test.
    #[test]
    fn inherent_identifiers_are_correct() {
        assert_eq!(&NTOBSRVE_INHERENT_IDENTIFIER, b"ntobsrve");
        assert_eq!(&FAOBSRVE_INHERENT_IDENTIFIER, b"faobsrve");
    }
}
