// Smoldot
// Copyright (C) 2019-2026  Parity Technologies (UK) Ltd.
// SPDX-License-Identifier: GPL-3.0-or-later WITH Classpath-exception-2.0

//! Sidecar SQLite persistence for the Cardano position cursor.
//!
//! Smoldot stores block / runtime state in its own SQLite database (see
//! `smoldot::database::full_sqlite`). We deliberately do **not** extend
//! that schema from the full-node crate — reaching into the library's
//! private DB shape would couple this integration to smoldot's internal
//! layout.
//!
//! Instead, the Cardano cursor lives in a tiny sidecar file next to the
//! main DB: `<datadir>/cardano-cursor.sqlite`. One table, one row. The
//! schema is stable enough that migrations are unlikely; if it ever needs
//! to change we version the table rather than the file.
//!
//! When `--tmp` is set the store uses `:memory:` and the cursor vanishes
//! on exit, matching the rest of smoldot's behavior under `--tmp`.

use crate::cardano_follower::types::CardanoPosition;
#[cfg(test)]
use crate::cardano_follower::types::{McBlockHash, TimestampUnixMillis};
use parity_scale_codec::{Decode, Encode};
use rusqlite::Connection;
use std::path::Path;
use std::sync::Mutex;

/// Single-row cursor store backed by a sidecar SQLite file.
///
/// Thread-safety: every call goes through an internal `Mutex` guarding the
/// `rusqlite::Connection`. Contention is not a concern — the cursor
/// updates once per finalized Midnight block (~6 s cadence).
pub struct CursorStore {
    conn: Mutex<Connection>,
}

/// Fatal errors from the cursor store.
#[derive(Debug, derive_more::Display, derive_more::Error)]
pub enum CursorError {
    /// Opening the SQLite file or creating the schema failed.
    #[display("cardano-cursor SQLite open failed: {_0}")]
    Open(rusqlite::Error),
    /// Reading or writing a row failed.
    #[display("cardano-cursor SQLite query failed: {_0}")]
    Query(rusqlite::Error),
    /// A stored cursor blob could not be SCALE-decoded. Indicates a schema
    /// drift between smoldot versions — treat as "cursor absent" rather
    /// than fatal once the store is seen in production.
    #[display("cardano-cursor decode failed: {_0}")]
    Decode(parity_scale_codec::Error),
}

impl CursorStore {
    /// Open or create the sidecar DB at the given path. Passing `None`
    /// opens an in-memory DB (used under `--tmp`).
    pub fn open(path: Option<&Path>) -> Result<Self, CursorError> {
        let conn = match path {
            Some(p) => Connection::open(p).map_err(CursorError::Open)?,
            None => Connection::open_in_memory().map_err(CursorError::Open)?,
        };

        // One table, one row. The `id = 0` constraint keeps us from
        // accidentally storing more than one cursor.
        conn.execute_batch(
            "CREATE TABLE IF NOT EXISTS cardano_cursor (
                 id      INTEGER PRIMARY KEY CHECK (id = 0),
                 scale   BLOB    NOT NULL
             );",
        )
        .map_err(CursorError::Open)?;

        Ok(Self { conn: Mutex::new(conn) })
    }

    /// Read the persisted cursor, if any. Returns `Ok(None)` when the
    /// table is empty (first boot). Stored-blob decode failures are
    /// surfaced as `Err(CursorError::Decode)` so operators see them —
    /// callers may choose to log and continue with `None`.
    pub fn load(&self) -> Result<Option<CardanoPosition>, CursorError> {
        let guard = self.conn.lock().unwrap();
        let bytes: Option<Vec<u8>> = guard
            .query_row(
                "SELECT scale FROM cardano_cursor WHERE id = 0",
                [],
                |row| row.get(0),
            )
            .map(Some)
            .or_else(|e| match e {
                rusqlite::Error::QueryReturnedNoRows => Ok(None),
                other => Err(other),
            })
            .map_err(CursorError::Query)?;

        match bytes {
            None => Ok(None),
            Some(b) => {
                let pos =
                    CardanoPosition::decode(&mut &b[..]).map_err(CursorError::Decode)?;
                Ok(Some(pos))
            }
        }
    }

    /// Overwrite the persisted cursor. Re-encodes atomically via SQLite's
    /// implicit transaction on a single `INSERT OR REPLACE`. Dead until
    /// Phase CA-2 wires it into the block-import path.
    #[allow(dead_code)]
    pub fn store(&self, position: &CardanoPosition) -> Result<(), CursorError> {
        let bytes = position.encode();
        let guard = self.conn.lock().unwrap();
        guard
            .execute(
                "INSERT OR REPLACE INTO cardano_cursor (id, scale) VALUES (0, ?1)",
                [&bytes],
            )
            .map_err(CursorError::Query)?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_position() -> CardanoPosition {
        CardanoPosition {
            block_hash: McBlockHash([0x11; 32]),
            block_number: 999,
            block_timestamp: TimestampUnixMillis(1_700_000_000_000),
            tx_index_in_block: 4,
        }
    }

    #[test]
    fn empty_on_fresh_store() {
        let store = CursorStore::open(None).unwrap();
        assert!(store.load().unwrap().is_none());
    }

    #[test]
    fn roundtrip_store_and_load() {
        let store = CursorStore::open(None).unwrap();
        let pos = sample_position();
        store.store(&pos).unwrap();
        assert_eq!(store.load().unwrap(), Some(pos));
    }

    #[test]
    fn overwrite_replaces_row() {
        let store = CursorStore::open(None).unwrap();
        store.store(&sample_position()).unwrap();
        let newer = CardanoPosition {
            block_hash: McBlockHash([0x22; 32]),
            block_number: 1000,
            block_timestamp: TimestampUnixMillis(1_700_000_006_000),
            tx_index_in_block: 0,
        };
        store.store(&newer).unwrap();
        assert_eq!(store.load().unwrap(), Some(newer));
    }

    #[test]
    fn file_backed_persists_across_reopens() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("cardano-cursor.sqlite");

        let pos = sample_position();
        {
            let store = CursorStore::open(Some(&path)).unwrap();
            store.store(&pos).unwrap();
        }
        {
            let store = CursorStore::open(Some(&path)).unwrap();
            assert_eq!(store.load().unwrap(), Some(pos));
        }
    }
}
