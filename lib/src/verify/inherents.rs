// Smoldot
// Copyright (C) 2019-2020  Parity Technologies (UK) Ltd.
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

//! Inherents, together with transactions, form the body of a block.
//!
//! The body of a block consists of a list of what is called extrinsics. An extrinsic can be
//! either a transaction, when it was submitted by a user, or an inherent, which is what this
//! module is about.
//!
//! When a block is authored, one of the first steps is for the block author to generate the list
//! of inherents. This is done by calling a runtime function, passing as parameter an encoded
//! [`InherentData`].
//!
//! When a block is later verified, the inherents are verified by calling a runtime function and
//! passing as parameter an encoded [`InherentData`] as well.

/// Values of the inherents to pass to the runtime.
///
/// Historically, the inherent data included an Aura or Babe slot number, using the identifiers
/// `auraslot` or `babeslot`. The runtime-side verification of the slot number has been removed in
/// May 2021, and all the checks performed by the runtime are now performed by the client instead.
/// Older runtime versions still require the slot number. For this reason, verifying the inherents
/// (calling `BlockBuilder_check_inherents`) of blocks that are using older runtime versions will
/// lead to errors concerning the Aura or Babe modules that should simply be ignored. Authoring
/// blocks using older runtime versions is not supported anymore.
///
/// Chain-specific inherents beyond the built-in `timstap0` timestamp go in
/// [`InherentData::additional`]. Each entry is a tuple of the 8-byte inherent identifier and its
/// already-encoded value (typically SCALE-encoded by the caller). The Midnight integration uses
/// this field for its `ntobsrve` and `faobsrve` Cardano-sourced inherents; see
/// `docs/cardano-dbsync-integration.md`.
#[derive(Debug, Default)]
pub struct InherentData {
    /// Number of milliseconds since the UNIX epoch when the block is generated, ignoring leap
    /// seconds.
    ///
    /// Its identifier passed to the runtime is: `timstap0`.
    pub timestamp: u64,
    /// Additional chain-specific inherent entries. Smoldot does not interpret these; each tuple
    /// is passed through to `BlockBuilder_check_inherents` after the built-in `timstap0` entry, in
    /// the order given. Empty for stock Substrate chains.
    pub additional: alloc::vec::Vec<([u8; 8], alloc::vec::Vec<u8>)>,
    // TODO: parachain-related inherents are missing
}

impl InherentData {
    /// Turns this list of inherents into a list that can be passed as parameter to the runtime.
    pub fn as_raw_list(
        &self,
    ) -> impl ExactSizeIterator<Item = ([u8; 8], alloc::vec::Vec<u8>)> + Clone + use<'_> {
        // Emit `timstap0` first, then every `additional` entry in order.
        let built_in = ([
            (*b"timstap0", self.timestamp.to_le_bytes().to_vec()),
        ])
        .into_iter();
        let additional = self
            .additional
            .iter()
            .map(|(id, value)| (*id, value.clone()));
        CombinedIter {
            built_in,
            additional,
            additional_len: self.additional.len(),
        }
    }

    /// Turns this list of inherents into a list that can be passed as parameter to the runtime.
    pub fn into_raw_list(
        self,
    ) -> impl ExactSizeIterator<Item = ([u8; 8], alloc::vec::Vec<u8>)> + Clone {
        let additional_len = self.additional.len();
        let built_in = ([
            (*b"timstap0", self.timestamp.to_le_bytes().to_vec()),
        ])
        .into_iter();
        let additional = self.additional.into_iter();
        CombinedIter {
            built_in,
            additional,
            additional_len,
        }
    }
}

/// Concatenation iterator for the built-in `timstap0` entry plus
/// [`InherentData::additional`]. Exists because `.chain(..)` on `std::array::IntoIter` doesn't
/// preserve `ExactSizeIterator`, which `check_inherents_parameter` needs. Clone-capable when both
/// halves are clone-capable.
#[derive(Clone)]
struct CombinedIter<B, A> {
    built_in: B,
    additional: A,
    additional_len: usize,
}

impl<B, A> Iterator for CombinedIter<B, A>
where
    B: Iterator<Item = ([u8; 8], alloc::vec::Vec<u8>)>,
    A: Iterator<Item = ([u8; 8], alloc::vec::Vec<u8>)>,
{
    type Item = ([u8; 8], alloc::vec::Vec<u8>);

    fn next(&mut self) -> Option<Self::Item> {
        if let Some(b) = self.built_in.next() {
            return Some(b);
        }
        let next = self.additional.next();
        if next.is_some() {
            self.additional_len = self.additional_len.saturating_sub(1);
        }
        next
    }

    fn size_hint(&self) -> (usize, Option<usize>) {
        let built_in = self.built_in.size_hint().0;
        let total = built_in + self.additional_len;
        (total, Some(total))
    }
}

impl<B, A> ExactSizeIterator for CombinedIter<B, A>
where
    B: ExactSizeIterator<Item = ([u8; 8], alloc::vec::Vec<u8>)>,
    A: Iterator<Item = ([u8; 8], alloc::vec::Vec<u8>)>,
{
    fn len(&self) -> usize {
        self.built_in.len() + self.additional_len
    }
}
