// Smoldot
// Copyright (C) 2019-2022  Parity Technologies (UK) Ltd.
// SPDX-License-Identifier: GPL-3.0-or-later WITH Classpath-exception-2.0

// This program is free software: you can redistribute it and/or modify
// it under the terms of the GNU General Public License as published by
// the Free Software Foundation, either version 3 of the License, or
// (at your option) any later version.

// This program is distributed in the hope that it will be useful,
// but WITHOUT ANY WARRANTY; without even the implied warranty of
// MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.  See the
// GNU General Public License for more details.

// You should have received a copy of the GNU General Public License
// along with this program.  If not, see <http://www.gnu.org/licenses/>.

//! Contains the list of all host functions, in other words functions that the runtime is allowed
//! to call.

use crate::executor::vm;

macro_rules! host_functions {
    ($(
        $(#[$attr:meta])*
        $ext:ident,
    )*) => {
        /// List of possible host functions.
        #[derive(Debug, Copy, Clone, PartialEq, Eq)]
        #[allow(non_camel_case_types)]
        pub enum HostFunction {
            $(
                $(#[$attr])*
                $ext,
            )*
        }

        impl HostFunction {
            /// Returns a host function given its name.
            pub fn by_name(name: &str) -> Option<Self> {
                $(
                    $(#[$attr])*
                    {
                        if name == stringify!($ext) {
                            return Some(HostFunction::$ext);
                        }
                    }
                )*
                None
            }

            /// Returns the name of this host function.
            pub fn name(&self) -> &'static str {
                match self {
                    $(
                        $(#[$attr])*
                        HostFunction::$ext => stringify!($ext),
                    )*
                }
            }
        }
    };
}

host_functions! {
    ext_storage_set_version_1,
    ext_storage_get_version_1,
    ext_storage_read_version_1,
    ext_storage_clear_version_1,
    ext_storage_exists_version_1,
    ext_storage_clear_prefix_version_1,
    ext_storage_clear_prefix_version_2,
    ext_storage_root_version_1,
    ext_storage_root_version_2,
    ext_storage_changes_root_version_1,
    ext_storage_next_key_version_1,
    ext_storage_append_version_1,
    ext_storage_start_transaction_version_1,
    ext_storage_rollback_transaction_version_1,
    ext_storage_commit_transaction_version_1,
    ext_storage_proof_size_storage_proof_size_version_1,
    ext_default_child_storage_get_version_1,
    ext_default_child_storage_read_version_1,
    ext_default_child_storage_storage_kill_version_1,
    ext_default_child_storage_storage_kill_version_2,
    ext_default_child_storage_storage_kill_version_3,
    ext_default_child_storage_clear_prefix_version_1,
    ext_default_child_storage_clear_prefix_version_2,
    ext_default_child_storage_set_version_1,
    ext_default_child_storage_clear_version_1,
    ext_default_child_storage_exists_version_1,
    ext_default_child_storage_next_key_version_1,
    ext_default_child_storage_root_version_1,
    ext_default_child_storage_root_version_2,
    ext_crypto_ed25519_public_keys_version_1,
    ext_crypto_ed25519_generate_version_1,
    ext_crypto_ed25519_sign_version_1,
    ext_crypto_ed25519_verify_version_1,
    ext_crypto_ed25519_batch_verify_version_1,
    ext_crypto_sr25519_public_keys_version_1,
    ext_crypto_sr25519_generate_version_1,
    ext_crypto_sr25519_sign_version_1,
    ext_crypto_sr25519_verify_version_1,
    ext_crypto_sr25519_verify_version_2,
    ext_crypto_sr25519_batch_verify_version_1,
    ext_crypto_ecdsa_generate_version_1,
    ext_crypto_ecdsa_sign_version_1,
    ext_crypto_ecdsa_public_keys_version_1,
    ext_crypto_ecdsa_verify_version_1,
    ext_crypto_ecdsa_verify_version_2,
    ext_crypto_ecdsa_sign_prehashed_version_1,
    ext_crypto_ecdsa_verify_prehashed_version_1,
    ext_crypto_ecdsa_batch_verify_version_1,
    ext_crypto_secp256k1_ecdsa_recover_version_1,
    ext_crypto_secp256k1_ecdsa_recover_version_2,
    ext_crypto_secp256k1_ecdsa_recover_compressed_version_1,
    ext_crypto_secp256k1_ecdsa_recover_compressed_version_2,
    ext_crypto_start_batch_verify_version_1,
    ext_crypto_finish_batch_verify_version_1,
    ext_hashing_keccak_256_version_1,
    ext_hashing_keccak_512_version_1,
    ext_hashing_sha2_256_version_1,
    ext_hashing_blake2_128_version_1,
    ext_hashing_blake2_256_version_1,
    ext_hashing_twox_64_version_1,
    ext_hashing_twox_128_version_1,
    ext_hashing_twox_256_version_1,
    ext_offchain_index_set_version_1,
    ext_offchain_index_clear_version_1,
    ext_offchain_is_validator_version_1,
    ext_offchain_submit_transaction_version_1,
    ext_offchain_network_state_version_1,
    ext_offchain_timestamp_version_1,
    ext_offchain_sleep_until_version_1,
    ext_offchain_random_seed_version_1,
    ext_offchain_local_storage_set_version_1,
    ext_offchain_local_storage_compare_and_set_version_1,
    ext_offchain_local_storage_get_version_1,
    ext_offchain_local_storage_clear_version_1,
    ext_offchain_http_request_start_version_1,
    ext_offchain_http_request_add_header_version_1,
    ext_offchain_http_request_write_body_version_1,
    ext_offchain_http_response_wait_version_1,
    ext_offchain_http_response_headers_version_1,
    ext_offchain_http_response_read_body_version_1,
    ext_trie_blake2_256_root_version_1,
    ext_trie_blake2_256_root_version_2,
    ext_trie_blake2_256_ordered_root_version_1,
    ext_trie_blake2_256_ordered_root_version_2,
    ext_trie_keccak_256_root_version_1,
    ext_trie_keccak_256_root_version_2,
    ext_trie_keccak_256_ordered_root_version_1,
    ext_trie_keccak_256_ordered_root_version_2,
    ext_trie_blake2_256_verify_proof_version_1,
    ext_trie_blake2_256_verify_proof_version_2,
    ext_trie_keccak_256_verify_proof_version_1,
    ext_trie_keccak_256_verify_proof_version_2,
    ext_misc_print_num_version_1,
    ext_misc_print_utf8_version_1,
    ext_misc_print_hex_version_1,
    ext_misc_runtime_version_version_1,
    ext_allocator_malloc_version_1,
    ext_allocator_free_version_1,
    ext_logging_log_version_1,
    ext_logging_max_level_version_1,
    ext_panic_handler_abort_on_panic_version_1,
    ext_transaction_index_index_version_1,
    ext_transaction_index_renew_version_1,

    // --- Midnight `ext_ledger_8_bridge_*_version_1` host functions ---
    // Source of truth: mn2/ledger/src/host_api/ledger_8.rs. The trait name
    // `Ledger8Bridge` maps to the wasm prefix `ext_ledger_8_bridge_`, and
    // every method takes `_version_1`. Signatures mirror what Substrate's
    // `#[runtime_interface]` + `pass_by` codegen emits: `PassFatPointerAnd*`
    // becomes `i64` (packed `(size << 32) | ptr`), `AllocateAndReturn*`
    // becomes an `i64` return, primitive `u32`/`u8`/`bool` become `i32`,
    // and `u64` stays `i64`.
    #[cfg(feature = "midnight")]
    ext_ledger_8_bridge_set_default_storage_version_1,
    #[cfg(feature = "midnight")]
    ext_ledger_8_bridge_flush_storage_version_1,
    #[cfg(feature = "midnight")]
    ext_ledger_8_bridge_post_block_update_version_1,
    #[cfg(feature = "midnight")]
    ext_ledger_8_bridge_get_version_version_1,
    #[cfg(feature = "midnight")]
    ext_ledger_8_bridge_apply_transaction_version_1,
    #[cfg(feature = "midnight")]
    ext_ledger_8_bridge_apply_system_transaction_version_1,
    #[cfg(feature = "midnight")]
    ext_ledger_8_bridge_validate_transaction_version_1,
    #[cfg(feature = "midnight")]
    ext_ledger_8_bridge_validate_guaranteed_execution_version_1,
    #[cfg(feature = "midnight")]
    ext_ledger_8_bridge_get_contract_state_version_1,
    #[cfg(feature = "midnight")]
    ext_ledger_8_bridge_get_decoded_transaction_version_1,
    #[cfg(feature = "midnight")]
    ext_ledger_8_bridge_get_zswap_chain_state_version_1,
    #[cfg(feature = "midnight")]
    ext_ledger_8_bridge_get_unclaimed_amount_version_1,
    #[cfg(feature = "midnight")]
    ext_ledger_8_bridge_get_ledger_parameters_version_1,
    #[cfg(feature = "midnight")]
    ext_ledger_8_bridge_get_transaction_cost_version_1,
    #[cfg(feature = "midnight")]
    ext_ledger_8_bridge_get_zswap_state_root_version_1,
    #[cfg(feature = "midnight")]
    ext_ledger_8_bridge_is_governance_allowed_system_tx_version_1,
    #[cfg(feature = "midnight")]
    ext_ledger_8_bridge_get_ledger_state_root_version_1,
    #[cfg(feature = "midnight")]
    ext_ledger_8_bridge_construct_cnight_generates_dust_event_version_1,
    #[cfg(feature = "midnight")]
    ext_ledger_8_bridge_construct_cnight_generates_dust_system_tx_version_1,
    #[cfg(feature = "midnight")]
    ext_ledger_8_bridge_construct_distribute_night_cardano_bridge_system_tx_version_1,
    #[cfg(feature = "midnight")]
    ext_ledger_8_bridge_construct_distribute_reserve_system_tx_version_1,
    #[cfg(feature = "midnight")]
    ext_ledger_8_bridge_construct_distribute_treasury_system_tx_version_1,
}

impl HostFunction {
    /// Returns the signature of this host function.
    // TODO: make this a `const fn` function
    pub fn signature(&self) -> vm::Signature {
        match *self {
            HostFunction::ext_storage_set_version_1 => {
                crate::signature!((vm::ValueType::I64, vm::ValueType::I64) => ())
            }
            HostFunction::ext_storage_get_version_1 => {
                crate::signature!((vm::ValueType::I64) => vm::ValueType::I64)
            }
            HostFunction::ext_storage_read_version_1 => {
                crate::signature!((vm::ValueType::I64, vm::ValueType::I64, vm::ValueType::I32) => vm::ValueType::I64)
            }
            HostFunction::ext_storage_clear_version_1 => {
                crate::signature!((vm::ValueType::I64) => ())
            }
            HostFunction::ext_storage_exists_version_1 => {
                crate::signature!((vm::ValueType::I64) => vm::ValueType::I32)
            }
            HostFunction::ext_storage_clear_prefix_version_1 => {
                crate::signature!((vm::ValueType::I64) => ())
            }
            HostFunction::ext_storage_clear_prefix_version_2 => {
                crate::signature!((vm::ValueType::I64, vm::ValueType::I64) => vm::ValueType::I64)
            }
            HostFunction::ext_storage_root_version_1 => crate::signature!(() => vm::ValueType::I64),
            HostFunction::ext_storage_root_version_2 => {
                crate::signature!((vm::ValueType::I32) => vm::ValueType::I64)
            }
            HostFunction::ext_storage_changes_root_version_1 => {
                crate::signature!((vm::ValueType::I64) => vm::ValueType::I64)
            }
            HostFunction::ext_storage_next_key_version_1 => {
                crate::signature!((vm::ValueType::I64) => vm::ValueType::I64)
            }
            HostFunction::ext_storage_append_version_1 => {
                crate::signature!((vm::ValueType::I64, vm::ValueType::I64) => ())
            }
            HostFunction::ext_storage_start_transaction_version_1 => crate::signature!(() => ()),
            HostFunction::ext_storage_rollback_transaction_version_1 => crate::signature!(() => ()),
            HostFunction::ext_storage_commit_transaction_version_1 => crate::signature!(() => ()),
            HostFunction::ext_storage_proof_size_storage_proof_size_version_1 => {
                crate::signature!(() => vm::ValueType::I64)
            }
            HostFunction::ext_default_child_storage_get_version_1 => {
                crate::signature!((vm::ValueType::I64, vm::ValueType::I64) => vm::ValueType::I64)
            }
            HostFunction::ext_default_child_storage_read_version_1 => {
                crate::signature!((vm::ValueType::I64, vm::ValueType::I64, vm::ValueType::I64, vm::ValueType::I32) => vm::ValueType::I64)
            }
            HostFunction::ext_default_child_storage_storage_kill_version_1 => {
                crate::signature!((vm::ValueType::I64) => ())
            }
            HostFunction::ext_default_child_storage_storage_kill_version_2 => {
                crate::signature!((vm::ValueType::I64, vm::ValueType::I64) => vm::ValueType::I32)
            }
            HostFunction::ext_default_child_storage_storage_kill_version_3 => {
                crate::signature!((vm::ValueType::I64, vm::ValueType::I64) => vm::ValueType::I64)
            }
            HostFunction::ext_default_child_storage_clear_prefix_version_1 => {
                crate::signature!((vm::ValueType::I64, vm::ValueType::I64) => ())
            }
            HostFunction::ext_default_child_storage_clear_prefix_version_2 => {
                crate::signature!((vm::ValueType::I64, vm::ValueType::I64, vm::ValueType::I64) => vm::ValueType::I64)
            }
            HostFunction::ext_default_child_storage_set_version_1 => {
                crate::signature!((vm::ValueType::I64, vm::ValueType::I64, vm::ValueType::I64) => ())
            }
            HostFunction::ext_default_child_storage_clear_version_1 => {
                crate::signature!((vm::ValueType::I64, vm::ValueType::I64) => ())
            }
            HostFunction::ext_default_child_storage_exists_version_1 => {
                crate::signature!((vm::ValueType::I64, vm::ValueType::I64) => vm::ValueType::I32)
            }
            HostFunction::ext_default_child_storage_next_key_version_1 => {
                crate::signature!((vm::ValueType::I64, vm::ValueType::I64) => vm::ValueType::I64)
            }
            HostFunction::ext_default_child_storage_root_version_1 => {
                crate::signature!((vm::ValueType::I64) => vm::ValueType::I64)
            }
            HostFunction::ext_default_child_storage_root_version_2 => {
                crate::signature!((vm::ValueType::I64, vm::ValueType::I32) => vm::ValueType::I64)
            }
            HostFunction::ext_crypto_ed25519_public_keys_version_1 => {
                crate::signature!((vm::ValueType::I32) => vm::ValueType::I64)
            }
            HostFunction::ext_crypto_ed25519_generate_version_1 => {
                crate::signature!((vm::ValueType::I32, vm::ValueType::I64) => vm::ValueType::I32)
            }
            HostFunction::ext_crypto_ed25519_sign_version_1 => {
                crate::signature!((vm::ValueType::I32, vm::ValueType::I32, vm::ValueType::I64) => vm::ValueType::I64)
            }
            HostFunction::ext_crypto_ed25519_verify_version_1 => {
                crate::signature!((vm::ValueType::I32, vm::ValueType::I64, vm::ValueType::I32) => vm::ValueType::I32)
            }
            HostFunction::ext_crypto_ed25519_batch_verify_version_1 => {
                crate::signature!((vm::ValueType::I32, vm::ValueType::I64, vm::ValueType::I32) => vm::ValueType::I32)
            }
            HostFunction::ext_crypto_sr25519_public_keys_version_1 => {
                crate::signature!((vm::ValueType::I32) => vm::ValueType::I64)
            }
            HostFunction::ext_crypto_sr25519_generate_version_1 => {
                crate::signature!((vm::ValueType::I32, vm::ValueType::I64) => vm::ValueType::I32)
            }
            HostFunction::ext_crypto_sr25519_sign_version_1 => {
                crate::signature!((vm::ValueType::I32, vm::ValueType::I32, vm::ValueType::I64) => vm::ValueType::I64)
            }
            HostFunction::ext_crypto_sr25519_verify_version_1 => {
                crate::signature!((vm::ValueType::I32, vm::ValueType::I64, vm::ValueType::I32) => vm::ValueType::I32)
            }
            HostFunction::ext_crypto_sr25519_verify_version_2 => {
                crate::signature!((vm::ValueType::I32, vm::ValueType::I64, vm::ValueType::I32) => vm::ValueType::I32)
            }
            HostFunction::ext_crypto_sr25519_batch_verify_version_1 => {
                crate::signature!((vm::ValueType::I32, vm::ValueType::I64, vm::ValueType::I32) => vm::ValueType::I32)
            }
            HostFunction::ext_crypto_ecdsa_generate_version_1 => {
                crate::signature!((vm::ValueType::I32, vm::ValueType::I64) => vm::ValueType::I32)
            }
            HostFunction::ext_crypto_ecdsa_sign_version_1 => {
                crate::signature!((vm::ValueType::I32, vm::ValueType::I32, vm::ValueType::I64) => vm::ValueType::I64)
            }
            HostFunction::ext_crypto_ecdsa_public_keys_version_1 => {
                crate::signature!((vm::ValueType::I64) => vm::ValueType::I64)
            }
            HostFunction::ext_crypto_ecdsa_verify_version_1 => {
                crate::signature!((vm::ValueType::I32, vm::ValueType::I64, vm::ValueType::I32) => vm::ValueType::I32)
            }
            HostFunction::ext_crypto_ecdsa_verify_version_2 => {
                crate::signature!((vm::ValueType::I32, vm::ValueType::I64, vm::ValueType::I32) => vm::ValueType::I32)
            }
            HostFunction::ext_crypto_ecdsa_sign_prehashed_version_1 => {
                crate::signature!((vm::ValueType::I32, vm::ValueType::I32, vm::ValueType::I64) => vm::ValueType::I64)
            }
            HostFunction::ext_crypto_ecdsa_verify_prehashed_version_1 => {
                crate::signature!((vm::ValueType::I32, vm::ValueType::I32, vm::ValueType::I32) => vm::ValueType::I32)
            }
            HostFunction::ext_crypto_ecdsa_batch_verify_version_1 => {
                crate::signature!((vm::ValueType::I32, vm::ValueType::I64, vm::ValueType::I32) => vm::ValueType::I32)
            }
            HostFunction::ext_crypto_secp256k1_ecdsa_recover_version_1 => {
                crate::signature!((vm::ValueType::I32, vm::ValueType::I32) => vm::ValueType::I64)
            }
            HostFunction::ext_crypto_secp256k1_ecdsa_recover_version_2 => {
                crate::signature!((vm::ValueType::I32, vm::ValueType::I32) => vm::ValueType::I64)
            }
            HostFunction::ext_crypto_secp256k1_ecdsa_recover_compressed_version_1 => {
                crate::signature!((vm::ValueType::I32, vm::ValueType::I32) => vm::ValueType::I64)
            }
            HostFunction::ext_crypto_secp256k1_ecdsa_recover_compressed_version_2 => {
                crate::signature!((vm::ValueType::I32, vm::ValueType::I32) => vm::ValueType::I64)
            }
            HostFunction::ext_crypto_start_batch_verify_version_1 => crate::signature!(() => ()),
            HostFunction::ext_crypto_finish_batch_verify_version_1 => {
                crate::signature!(() => vm::ValueType::I32)
            }
            HostFunction::ext_hashing_keccak_256_version_1 => {
                crate::signature!((vm::ValueType::I64) => vm::ValueType::I32)
            }
            HostFunction::ext_hashing_keccak_512_version_1 => {
                crate::signature!((vm::ValueType::I64) => vm::ValueType::I32)
            }
            HostFunction::ext_hashing_sha2_256_version_1 => {
                crate::signature!((vm::ValueType::I64) => vm::ValueType::I32)
            }
            HostFunction::ext_hashing_blake2_128_version_1 => {
                crate::signature!((vm::ValueType::I64) => vm::ValueType::I32)
            }
            HostFunction::ext_hashing_blake2_256_version_1 => {
                crate::signature!((vm::ValueType::I64) => vm::ValueType::I32)
            }
            HostFunction::ext_hashing_twox_64_version_1 => {
                crate::signature!((vm::ValueType::I64) => vm::ValueType::I32)
            }
            HostFunction::ext_hashing_twox_128_version_1 => {
                crate::signature!((vm::ValueType::I64) => vm::ValueType::I32)
            }
            HostFunction::ext_hashing_twox_256_version_1 => {
                crate::signature!((vm::ValueType::I64) => vm::ValueType::I32)
            }
            HostFunction::ext_offchain_index_set_version_1 => {
                crate::signature!((vm::ValueType::I64, vm::ValueType::I64) => ())
            }
            HostFunction::ext_offchain_index_clear_version_1 => {
                crate::signature!((vm::ValueType::I64) => ())
            }
            HostFunction::ext_offchain_is_validator_version_1 => {
                crate::signature!(() => vm::ValueType::I32)
            }
            HostFunction::ext_offchain_submit_transaction_version_1 => {
                crate::signature!((vm::ValueType::I64) => vm::ValueType::I64)
            }
            HostFunction::ext_offchain_network_state_version_1 => {
                crate::signature!(() => vm::ValueType::I64)
            }
            HostFunction::ext_offchain_timestamp_version_1 => {
                crate::signature!(() => vm::ValueType::I64)
            }
            HostFunction::ext_offchain_sleep_until_version_1 => {
                crate::signature!((vm::ValueType::I64) => ())
            }
            HostFunction::ext_offchain_random_seed_version_1 => {
                crate::signature!(() => vm::ValueType::I32)
            }
            HostFunction::ext_offchain_local_storage_set_version_1 => {
                crate::signature!((vm::ValueType::I32, vm::ValueType::I64, vm::ValueType::I64) => ())
            }
            HostFunction::ext_offchain_local_storage_compare_and_set_version_1 => {
                crate::signature!((vm::ValueType::I32, vm::ValueType::I64, vm::ValueType::I64, vm::ValueType::I64) => vm::ValueType::I32)
            }
            HostFunction::ext_offchain_local_storage_get_version_1 => {
                crate::signature!((vm::ValueType::I32, vm::ValueType::I64) => vm::ValueType::I64)
            }
            HostFunction::ext_offchain_local_storage_clear_version_1 => {
                crate::signature!((vm::ValueType::I32, vm::ValueType::I64) => ())
            }
            HostFunction::ext_offchain_http_request_start_version_1 => {
                crate::signature!((vm::ValueType::I64, vm::ValueType::I64, vm::ValueType::I64) => vm::ValueType::I64)
            }
            HostFunction::ext_offchain_http_request_add_header_version_1 => {
                crate::signature!((vm::ValueType::I32, vm::ValueType::I64, vm::ValueType::I64) => vm::ValueType::I64)
            }
            HostFunction::ext_offchain_http_request_write_body_version_1 => {
                crate::signature!((vm::ValueType::I32, vm::ValueType::I64, vm::ValueType::I64) => vm::ValueType::I64)
            }
            HostFunction::ext_offchain_http_response_wait_version_1 => {
                crate::signature!((vm::ValueType::I64, vm::ValueType::I64) => vm::ValueType::I64)
            }
            HostFunction::ext_offchain_http_response_headers_version_1 => {
                crate::signature!((vm::ValueType::I64) => vm::ValueType::I64)
            }
            HostFunction::ext_offchain_http_response_read_body_version_1 => {
                crate::signature!((vm::ValueType::I32, vm::ValueType::I64, vm::ValueType::I64) => vm::ValueType::I64)
            }
            HostFunction::ext_trie_blake2_256_root_version_1 => {
                crate::signature!((vm::ValueType::I64) => vm::ValueType::I32)
            }
            HostFunction::ext_trie_blake2_256_root_version_2 => {
                crate::signature!((vm::ValueType::I64, vm::ValueType::I32) => vm::ValueType::I32)
            }
            HostFunction::ext_trie_blake2_256_ordered_root_version_1 => {
                crate::signature!((vm::ValueType::I64) => vm::ValueType::I32)
            }
            HostFunction::ext_trie_blake2_256_ordered_root_version_2 => {
                crate::signature!((vm::ValueType::I64, vm::ValueType::I32) => vm::ValueType::I32)
            }
            HostFunction::ext_trie_keccak_256_root_version_1 => {
                crate::signature!((vm::ValueType::I64) => vm::ValueType::I32)
            }
            HostFunction::ext_trie_keccak_256_root_version_2 => {
                crate::signature!((vm::ValueType::I64, vm::ValueType::I32) => vm::ValueType::I32)
            }
            HostFunction::ext_trie_keccak_256_ordered_root_version_1 => {
                crate::signature!((vm::ValueType::I64) => vm::ValueType::I32)
            }
            HostFunction::ext_trie_keccak_256_ordered_root_version_2 => {
                crate::signature!((vm::ValueType::I64, vm::ValueType::I32) => vm::ValueType::I32)
            }
            HostFunction::ext_trie_blake2_256_verify_proof_version_1 => {
                crate::signature!((vm::ValueType::I32, vm::ValueType::I64, vm::ValueType::I64, vm::ValueType::I64) => vm::ValueType::I32)
            }
            HostFunction::ext_trie_blake2_256_verify_proof_version_2 => {
                crate::signature!((vm::ValueType::I32, vm::ValueType::I64, vm::ValueType::I64, vm::ValueType::I64, vm::ValueType::I32) => vm::ValueType::I32)
            }
            HostFunction::ext_trie_keccak_256_verify_proof_version_1 => {
                crate::signature!((vm::ValueType::I32, vm::ValueType::I64, vm::ValueType::I64, vm::ValueType::I64) => vm::ValueType::I32)
            }
            HostFunction::ext_trie_keccak_256_verify_proof_version_2 => {
                crate::signature!((vm::ValueType::I32, vm::ValueType::I64, vm::ValueType::I64, vm::ValueType::I64, vm::ValueType::I32) => vm::ValueType::I32)
            }
            HostFunction::ext_misc_print_num_version_1 => {
                crate::signature!((vm::ValueType::I64) => ())
            }
            HostFunction::ext_misc_print_utf8_version_1 => {
                crate::signature!((vm::ValueType::I64) => ())
            }
            HostFunction::ext_misc_print_hex_version_1 => {
                crate::signature!((vm::ValueType::I64) => ())
            }
            HostFunction::ext_misc_runtime_version_version_1 => {
                crate::signature!((vm::ValueType::I64) => vm::ValueType::I64)
            }
            HostFunction::ext_allocator_malloc_version_1 => {
                crate::signature!((vm::ValueType::I32) => vm::ValueType::I32)
            }
            HostFunction::ext_allocator_free_version_1 => {
                crate::signature!((vm::ValueType::I32) => ())
            }
            HostFunction::ext_logging_log_version_1 => {
                crate::signature!((vm::ValueType::I32, vm::ValueType::I64, vm::ValueType::I64) => ())
            }
            HostFunction::ext_logging_max_level_version_1 => {
                crate::signature!(() => vm::ValueType::I32)
            }
            HostFunction::ext_panic_handler_abort_on_panic_version_1 => {
                crate::signature!((vm::ValueType::I64) => ())
            }
            HostFunction::ext_transaction_index_index_version_1 => {
                crate::signature!((vm::ValueType::I32, vm::ValueType::I32, vm::ValueType::I32) => ())
            }
            HostFunction::ext_transaction_index_renew_version_1 => {
                crate::signature!((vm::ValueType::I32, vm::ValueType::I32) => ())
            }

            // --- Midnight `ext_ledger_8_bridge_*_version_1` host functions ---
            #[cfg(feature = "midnight")]
            HostFunction::ext_ledger_8_bridge_set_default_storage_version_1 => {
                crate::signature!(() => ())
            }
            #[cfg(feature = "midnight")]
            HostFunction::ext_ledger_8_bridge_flush_storage_version_1 => {
                crate::signature!(() => ())
            }
            #[cfg(feature = "midnight")]
            HostFunction::ext_ledger_8_bridge_post_block_update_version_1 => {
                // (state_key: &[u8], block_context: BlockContext) -> Result<Vec<u8>, Err>
                crate::signature!((vm::ValueType::I64, vm::ValueType::I64) => vm::ValueType::I64)
            }
            #[cfg(feature = "midnight")]
            HostFunction::ext_ledger_8_bridge_get_version_version_1 => {
                // () -> Vec<u8>
                crate::signature!(() => vm::ValueType::I64)
            }
            #[cfg(feature = "midnight")]
            HostFunction::ext_ledger_8_bridge_apply_transaction_version_1 => {
                // (state_key, tx, block_context, runtime_version: u32)
                crate::signature!((vm::ValueType::I64, vm::ValueType::I64, vm::ValueType::I64, vm::ValueType::I32) => vm::ValueType::I64)
            }
            #[cfg(feature = "midnight")]
            HostFunction::ext_ledger_8_bridge_apply_system_transaction_version_1 => {
                crate::signature!((vm::ValueType::I64, vm::ValueType::I64, vm::ValueType::I64, vm::ValueType::I32) => vm::ValueType::I64)
            }
            #[cfg(feature = "midnight")]
            HostFunction::ext_ledger_8_bridge_validate_transaction_version_1 => {
                // (state_key, tx, block_context, runtime_version: u32, max_weight: u64)
                crate::signature!((vm::ValueType::I64, vm::ValueType::I64, vm::ValueType::I64, vm::ValueType::I32, vm::ValueType::I64) => vm::ValueType::I64)
            }
            #[cfg(feature = "midnight")]
            HostFunction::ext_ledger_8_bridge_validate_guaranteed_execution_version_1 => {
                crate::signature!((vm::ValueType::I64, vm::ValueType::I64, vm::ValueType::I64, vm::ValueType::I32) => vm::ValueType::I64)
            }
            #[cfg(feature = "midnight")]
            HostFunction::ext_ledger_8_bridge_get_contract_state_version_1 => {
                crate::signature!((vm::ValueType::I64, vm::ValueType::I64) => vm::ValueType::I64)
            }
            #[cfg(feature = "midnight")]
            HostFunction::ext_ledger_8_bridge_get_decoded_transaction_version_1 => {
                crate::signature!((vm::ValueType::I64) => vm::ValueType::I64)
            }
            #[cfg(feature = "midnight")]
            HostFunction::ext_ledger_8_bridge_get_zswap_chain_state_version_1 => {
                crate::signature!((vm::ValueType::I64, vm::ValueType::I64) => vm::ValueType::I64)
            }
            #[cfg(feature = "midnight")]
            HostFunction::ext_ledger_8_bridge_get_unclaimed_amount_version_1 => {
                crate::signature!((vm::ValueType::I64, vm::ValueType::I64) => vm::ValueType::I64)
            }
            #[cfg(feature = "midnight")]
            HostFunction::ext_ledger_8_bridge_get_ledger_parameters_version_1 => {
                crate::signature!((vm::ValueType::I64) => vm::ValueType::I64)
            }
            #[cfg(feature = "midnight")]
            HostFunction::ext_ledger_8_bridge_get_transaction_cost_version_1 => {
                // (state_key, tx, block_context, max_weight: u64)
                crate::signature!((vm::ValueType::I64, vm::ValueType::I64, vm::ValueType::I64, vm::ValueType::I64) => vm::ValueType::I64)
            }
            #[cfg(feature = "midnight")]
            HostFunction::ext_ledger_8_bridge_get_zswap_state_root_version_1 => {
                crate::signature!((vm::ValueType::I64) => vm::ValueType::I64)
            }
            #[cfg(feature = "midnight")]
            HostFunction::ext_ledger_8_bridge_is_governance_allowed_system_tx_version_1 => {
                // bool return -> i32
                crate::signature!((vm::ValueType::I64) => vm::ValueType::I32)
            }
            #[cfg(feature = "midnight")]
            HostFunction::ext_ledger_8_bridge_get_ledger_state_root_version_1 => {
                crate::signature!((vm::ValueType::I64) => vm::ValueType::I64)
            }
            #[cfg(feature = "midnight")]
            HostFunction::ext_ledger_8_bridge_construct_cnight_generates_dust_event_version_1 => {
                // (value: u128 via fat-ptr, owner: &[u8], time: u64, action: u8, nonce: [u8;32] via fat-ptr)
                crate::signature!((vm::ValueType::I64, vm::ValueType::I64, vm::ValueType::I64, vm::ValueType::I32, vm::ValueType::I64) => vm::ValueType::I64)
            }
            #[cfg(feature = "midnight")]
            HostFunction::ext_ledger_8_bridge_construct_cnight_generates_dust_system_tx_version_1 => {
                // (events: Vec<Vec<u8>> via fat-ptr)
                crate::signature!((vm::ValueType::I64) => vm::ValueType::I64)
            }
            #[cfg(feature = "midnight")]
            HostFunction::ext_ledger_8_bridge_construct_distribute_night_cardano_bridge_system_tx_version_1 => {
                // (amount: u128, target_address_bytes: &[u8], nonce_bytes: [u8;32])
                crate::signature!((vm::ValueType::I64, vm::ValueType::I64, vm::ValueType::I64) => vm::ValueType::I64)
            }
            #[cfg(feature = "midnight")]
            HostFunction::ext_ledger_8_bridge_construct_distribute_reserve_system_tx_version_1 => {
                crate::signature!((vm::ValueType::I64) => vm::ValueType::I64)
            }
            #[cfg(feature = "midnight")]
            HostFunction::ext_ledger_8_bridge_construct_distribute_treasury_system_tx_version_1 => {
                crate::signature!((vm::ValueType::I64) => vm::ValueType::I64)
            }
        }
    }
}
