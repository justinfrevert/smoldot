// Smoldot
// Copyright (C) 2019-2026  Parity Technologies (UK) Ltd.
// SPDX-License-Identifier: GPL-3.0-or-later WITH Classpath-exception-2.0

//! Cardano db-sync follower for the Midnight custom inherents.
//!
//! Smoldot follows a Midnight chain whose block bodies include two
//! Cardano-sourced inherents (`ntobsrve`, `faobsrve`). This module owns the
//! code that produces the byte-identical inherent payloads by querying a
//! PostgreSQL instance populated by `cardano-db-sync`.
//!
//! See `docs/cardano-dbsync-integration.md` for the full design. The module
//! is active whenever the `midnight` feature is enabled on the full-node
//! crate (and transitively on `smoldot`).
//!
//! Phase status (2026-04-24):
//!   * CA-0 payload types and round-trip tests: implemented (see `types`).
//!   * CA-1 connection + health check + cursor: implemented.
//!   * CA-2 ntobsrve payload producer: implemented (see `cnight`);
//!     consensus-service wiring is behind the `#[ca2_wired]` flag in
//!     `consensus_service.rs` — currently still passing `Vec::new()` to
//!     `check_inherents_parameter` until CA-2.4 sources the `current_tip`
//!     from the parent Midnight block.
//!
//! Runtime bridging: smoldot's full-node runs on `smol`, but `sqlx` is
//! hard-coupled to `tokio`. We use `async_compat::Compat` to wrap each
//! future at the call site; that makes the future driveable by `smol`'s
//! executor while internally having access to a Tokio reactor. No dedicated
//! runtime thread is spawned.

pub mod cardano_encoding;
pub mod cnight;
pub mod config;
pub mod cursor;
pub mod federated_authority;
pub mod queries;
pub mod rows;
pub mod types;

use async_compat::CompatExt as _;
use sqlx::postgres::{PgConnectOptions, PgPoolOptions};
use std::sync::Arc;
use std::time::Duration;

pub use cnight::NtObsrveError;
pub use config::{CNightConfigLoadError, CardanoFollowerConfig};
pub use cursor::CursorStore;
pub use federated_authority::FaObsrveError;

/// Minimum db-sync major schema version smoldot knows how to read. Bumped
/// only when a confirmed schema change would break our queries; pre-13
/// schemas used a very different column set and are unlikely to be
/// encountered in practice.
pub const MIN_SUPPORTED_SCHEMA_MAJOR: i32 = 13;

/// Pre-runtime digest engine id used by Midnight / partner-chains to
/// record the "main chain reference hash" the block producer saw at
/// authoring time. Upstream constant: `sidechain_mc_hash::MC_HASH_DIGEST_ID`
/// at `mn2/partner-chains/toolkit/sidechain/sidechain-mc-hash/src/lib.rs:199`.
///
/// The digest item has this layout:
///     DigestItem::PreRuntime(`mcsh`, <32-byte McBlockHash>)
///
/// Every Midnight block after genesis carries one. The block author
/// picked a "latest stable Cardano block" at the block's slot time and
/// wrote its hash here; verifiers use the *same* hash to reconstruct the
/// `ntobsrve` / `faobsrve` inherent payloads and compare them to what the
/// block body contains. If we don't read this value back we can't produce
/// byte-matching inherents — see `docs/cardano-dbsync-integration.md` §CA-2.
pub const MC_HASH_DIGEST_ID: [u8; 4] = *b"mcsh";

/// Extract the `mc_hash` reference from the pre-runtime digest of a
/// Midnight block header. Returns `None` when:
///   * the header doesn't decode (pathological — smoldot already decoded
///     it before reaching us),
///   * the `mcsh` pre-runtime item is absent (genesis, or a stock
///     non-partner-chain block), or
///   * the payload isn't exactly 32 bytes.
///
/// Errors are logged by the caller, not returned, so that a malformed
/// header doesn't prevent the node from advancing — the caller falls back
/// to an empty `additional_inherents` list, reproducing the pre-CA-2.4
/// behaviour for that single block.
pub fn extract_mc_hash_from_header(
    block_header: &[u8],
    block_number_bytes: usize,
) -> Option<types::McBlockHash> {
    let decoded = smoldot::header::decode(block_header, block_number_bytes).ok()?;
    for item in decoded.digest.logs() {
        if let smoldot::header::DigestItemRef::UnknownPreRuntime { engine, opaque } = item {
            if engine == MC_HASH_DIGEST_ID {
                if opaque.len() == 32 {
                    let mut bytes = [0u8; 32];
                    bytes.copy_from_slice(opaque);
                    return Some(types::McBlockHash(bytes));
                } else {
                    return None;
                }
            }
        }
    }
    None
}

/// Handle to a `cardano-db-sync` PostgreSQL instance, used by the inherent
/// provider path (CA-2 onwards) to build the `ntobsrve` and `faobsrve`
/// payloads for each Midnight block.
///
/// Construct via [`CardanoFollower::connect`]; the constructor runs a
/// schema-version query and a tip query, logs both, and errors fast if the
/// schema is outside the supported range. After CA-1 the value is held
/// inside `ConsensusService` as `Option<Arc<CardanoFollower>>`; `None`
/// means no URL was configured and smoldot falls back to the dev-mode
/// replay provider.
pub struct CardanoFollower {
    pool: sqlx::PgPool,
    /// Combined Cardano-side config — cNight + federated-authority
    /// addresses/policies. Held by the follower so every producer call
    /// can access it without re-loading the JSON.
    config: Arc<CardanoFollowerConfig>,
    /// Cached snapshot of db-sync's tip at startup. Purely informational;
    /// the real inherent queries take a position cursor and don't re-read
    /// this value.
    startup_tip: Option<i64>,
    /// db-sync's reported schema version (schema_version.stage_one) at
    /// startup. Stored so later phases can branch on it if we ever need a
    /// query variant.
    schema_version_stage_one: i32,
}

/// Fatal errors raised by [`CardanoFollower::connect`].
#[derive(Debug, derive_more::Display, derive_more::Error)]
pub enum ConnectError {
    /// The connection URL could not be parsed.
    #[display("cardano-db-sync URL is invalid: {_0}")]
    InvalidUrl(sqlx::Error),
    /// The TCP / TLS handshake or the initial Postgres handshake failed.
    #[display("cardano-db-sync connection failed: {_0}")]
    Connect(sqlx::Error),
    /// db-sync was reachable but its `schema_version` table is missing or
    /// has an unexpected shape. Almost always means we connected to a
    /// non-db-sync database by mistake.
    #[display("cardano-db-sync schema_version query failed: {_0}")]
    SchemaVersionQuery(sqlx::Error),
    /// db-sync's schema is older than what smoldot knows how to read.
    #[display(
        "cardano-db-sync schema too old: stage_one={found}, minimum supported={min}"
    )]
    SchemaTooOld {
        found: i32,
        min: i32,
    },
    /// The `block` tip query failed. Unlike schema version, missing rows
    /// here are fine (an empty db-sync has no blocks yet); only a SQL
    /// error is fatal.
    #[display("cardano-db-sync tip query failed: {_0}")]
    TipQuery(sqlx::Error),
}

impl CardanoFollower {
    /// Open a pool and run the startup health check. Returns fast on any
    /// fatal error so the node fails with a clear diagnostic instead of
    /// crashing later inside the block-import loop.
    ///
    /// Call from an `async` context. The returned future runs internal
    /// futures under `async_compat::Compat`, so it is safe to `.await`
    /// from `smol` tasks even though `sqlx` uses Tokio.
    pub async fn connect(
        url: &str,
        config: Arc<CardanoFollowerConfig>,
        log_callback: Arc<dyn crate::LogCallback + Send + Sync>,
    ) -> Result<Arc<Self>, ConnectError> {
        let connect_options: PgConnectOptions =
            url.parse().map_err(ConnectError::InvalidUrl)?;

        // Small pool by design: the inherent path is sequential per block
        // and we expect at most a handful of concurrent queries. Raising
        // this would only matter for the RPC-passthrough work that's
        // out-of-scope for this spec.
        let pool = PgPoolOptions::new()
            .max_connections(4)
            .acquire_timeout(Duration::from_secs(10))
            .connect_with(connect_options)
            .compat()
            .await
            .map_err(ConnectError::Connect)?;

        // Schema version. db-sync exposes three integer "stage" columns.
        // `stage_one` is the major schema revision; `stage_two` /
        // `stage_three` are additive within a stage_one. We only read
        // stage_one here, which is what the query-compatibility contract
        // hinges on.
        let (schema_version_stage_one,): (i32,) =
            sqlx::query_as("SELECT stage_one FROM schema_version ORDER BY id DESC LIMIT 1")
                .fetch_one(&pool)
                .compat()
                .await
                .map_err(ConnectError::SchemaVersionQuery)?;

        if schema_version_stage_one < MIN_SUPPORTED_SCHEMA_MAJOR {
            return Err(ConnectError::SchemaTooOld {
                found: schema_version_stage_one,
                min: MIN_SUPPORTED_SCHEMA_MAJOR,
            });
        }

        // Tip. An empty db-sync yields `NULL`, which `sqlx` surfaces as
        // `None` rather than an error — treat that case as "no tip yet".
        let startup_tip: Option<i64> =
            sqlx::query_scalar("SELECT MAX(block_no) FROM block")
                .fetch_one(&pool)
                .compat()
                .await
                .map_err(ConnectError::TipQuery)?;

        log_callback.log(
            crate::LogLevel::Info,
            format!(
                "cardano-follower-connected; db_sync_tip={}; schema_version_stage_one={}",
                startup_tip
                    .map(|n| n.to_string())
                    .unwrap_or_else(|| "none".to_string()),
                schema_version_stage_one,
            ),
        );

        Ok(Arc::new(Self {
            pool,
            config,
            startup_tip,
            schema_version_stage_one,
        }))
    }

    /// Build an `ntobsrve` SCALE payload for a Midnight block whose
    /// observation target is the Cardano block at `current_tip_hash`.
    /// Returns the encoded bytes plus the cursor for the next block.
    ///
    /// `start_cursor` is typically the `next_cardano_position` that came
    /// out of the previous block's payload, or (on first use after a
    /// restart) the cursor rehydrated from the sidecar SQLite store.
    #[allow(dead_code)]
    pub async fn build_ntobsrve(
        &self,
        start_cursor: &types::CardanoPosition,
        current_tip_hash: types::McBlockHash,
        tx_capacity: usize,
    ) -> Result<(Vec<u8>, types::CardanoPosition), NtObsrveError> {
        cnight::build_ntobsrve_payload(
            &self.pool,
            &self.config.cnight,
            start_cursor,
            current_tip_hash,
            tx_capacity,
        )
        .await
    }

    /// Build a `faobsrve` SCALE payload observing up to the Cardano
    /// block at `mc_block_hash`. Point-in-time snapshot; no cursor.
    /// The `network_id` argument is pulled through so the signature
    /// matches ntobsrve's — inside, the SQL queries don't need it.
    #[allow(dead_code)]
    pub async fn build_faobsrve(
        &self,
        network_id: cardano_encoding::CardanoNetworkId,
        mc_block_hash: types::McBlockHash,
    ) -> Result<Vec<u8>, FaObsrveError> {
        federated_authority::build_faobsrve_payload(
            &self.pool,
            &self.config.federated_authority,
            network_id,
            mc_block_hash,
        )
        .await
    }

    /// Access to the loaded config, for code paths that need
    /// addresses / policy ids without going through a query.
    #[allow(dead_code)]
    pub fn config(&self) -> &CardanoFollowerConfig {
        &self.config
    }

    /// Expose the underlying pool for CA-2 query code. Intentionally
    /// `pub(crate)` — external callers must go through typed query helpers
    /// (landing in CA-2) rather than ad-hoc SQL.
    #[allow(dead_code)]
    pub(crate) fn pool(&self) -> &sqlx::PgPool {
        &self.pool
    }

    /// The db-sync tip observed at startup. Purely informational.
    #[allow(dead_code)]
    pub fn startup_tip(&self) -> Option<i64> {
        self.startup_tip
    }

    /// db-sync schema `stage_one` reported at startup.
    #[allow(dead_code)]
    pub fn schema_version_stage_one(&self) -> i32 {
        self.schema_version_stage_one
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Build a minimal valid SCALE-encoded Substrate header with the given
    /// pre-runtime digest items. Constructed by hand so the test doesn't
    /// need a running chain.
    fn encode_header_with_digests(digests: &[(&[u8; 4], &[u8])]) -> Vec<u8> {
        let mut out = Vec::new();
        // parent_hash: 32 zero bytes
        out.extend_from_slice(&[0u8; 32]);
        // number: compact u32, value 1
        out.push(0x04);
        // state_root: 32 zero bytes
        out.extend_from_slice(&[0u8; 32]);
        // extrinsics_root: 32 zero bytes
        out.extend_from_slice(&[0u8; 32]);
        // digest: compact length of logs list
        let len = digests.len();
        assert!(len < 64, "test only supports single-byte compact");
        out.push(((len as u8) << 2) & 0xff);
        // Each digest item: PreRuntime variant tag (0x06) + engine (4 bytes)
        // + opaque bytes (SCALE-length-prefixed).
        for (engine, opaque) in digests {
            out.push(0x06);
            out.extend_from_slice(engine.as_slice());
            assert!(opaque.len() < 64);
            out.push(((opaque.len() as u8) << 2) & 0xff);
            out.extend_from_slice(opaque);
        }
        out
    }

    #[test]
    fn extracts_mcsh_from_pre_runtime_digest() {
        let mc_hash_bytes = [0xaa; 32];
        let header = encode_header_with_digests(&[
            (b"aura", &[1, 2, 3, 4, 5, 6, 7, 8]),
            (b"mcsh", &mc_hash_bytes),
        ]);
        let extracted = extract_mc_hash_from_header(&header, 4);
        assert_eq!(extracted, Some(types::McBlockHash(mc_hash_bytes)));
    }

    #[test]
    fn returns_none_when_mcsh_absent() {
        let header = encode_header_with_digests(&[(b"aura", &[1, 2, 3, 4, 5, 6, 7, 8])]);
        let extracted = extract_mc_hash_from_header(&header, 4);
        assert!(extracted.is_none());
    }

    #[test]
    fn returns_none_when_mcsh_payload_wrong_length() {
        // Only 31 bytes instead of 32 — treat as corrupt rather than
        // guess which byte is missing.
        let header = encode_header_with_digests(&[(b"mcsh", &[0xbb; 31])]);
        let extracted = extract_mc_hash_from_header(&header, 4);
        assert!(extracted.is_none());
    }
}
