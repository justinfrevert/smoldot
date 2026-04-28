// Smoldot
// Copyright (C) 2019-2026  Parity Technologies (UK) Ltd.
// SPDX-License-Identifier: GPL-3.0-or-later WITH Classpath-exception-2.0

//! Support for running the Midnight Substrate runtime inside smoldot's VM.
//!
//! Activated by the `midnight` Cargo feature. See `docs/midnight-integration.md`
//! for the full design. This module currently contains only the Phase 1
//! scaffolding: a context struct and benign-default return-value helpers used
//! by the stub dispatch arms in `host.rs`. Real semantic implementations land
//! in Phases 2–4 and will link the upstream `midnight-*` ledger crates.

use alloc::{sync::Arc, vec, vec::Vec};

/// Callback invoked by each stub bridge dispatch arm so that the outer full
/// node can surface the fact that the Midnight runtime reached an
/// unimplemented bridge function. Boxed as `Arc<dyn Fn>` so the context can
/// be shared between the VM and the caller without leaking the concrete
/// logger type into `lib/`.
pub type StubCallback = Arc<dyn Fn(&'static str) + Send + Sync>;

/// State shared with the VM dispatcher while a Midnight runtime is running.
///
/// In later phases this struct will own the ParityDB handle, the
/// `BlockContext` for the block currently being executed, and any decoded
/// `LedgerParameters`. For Phase 1 it only tracks which ledger state key the
/// runtime has told us to read/write against and the diagnostic callback.
#[derive(Clone, Default)]
pub struct MidnightHostCtx {
    /// The "state key" the Midnight pallet passes to nearly every bridge
    /// function. Phase 1 doesn't interpret it; it's stored so that Phase 3
    /// storage lifecycle code can follow.
    pub current_state_key: Vec<u8>,

    /// Optional logger fired once per stub bridge call. Lets the full-node
    /// print a warning per function without smoldot's `lib/` depending on
    /// the `log` crate (which is forbidden here — see `lib/Cargo.toml`).
    pub on_stub_call: Option<StubCallback>,
}

impl MidnightHostCtx {
    pub fn new() -> Self {
        Self::default()
    }

    /// Fires the stub-call diagnostic when a dispatch arm hits an
    /// unimplemented Midnight bridge function. If a callback is wired, it
    /// runs; otherwise — and only when `feature = "std"` is on — the fact
    /// that the stub was hit is written to stderr so Phase 1 is observable
    /// without additional plumbing. In `no_std` builds (e.g.
    /// `smoldot-light-wasm` for the browser) the fallback is a no-op; wire
    /// `on_stub_call` to surface stub calls in those targets. Dead when
    /// `feature = "midnight"` is off because no dispatch arm invokes it.
    #[cfg_attr(not(feature = "midnight"), allow(dead_code))]
    pub(crate) fn note_stub_call(&self, function_name: &'static str) {
        if let Some(cb) = self.on_stub_call.as_ref() {
            cb(function_name);
            return;
        }
        #[cfg(all(feature = "midnight", feature = "std"))]
        {
            // The `log` crate is forbidden in this crate per the header of
            // lib/Cargo.toml; `eprintln!` is the only available stderr path.
            eprintln!(
                "midnight-bridge-stub: {function_name} called (returning benign default — Phase 1 stub, not yet implemented)"
            );
            // Mark the parameter as used in the no-std-only-`midnight` build.
            let _ = function_name;
        }
        #[cfg(not(all(feature = "midnight", feature = "std")))]
        let _ = function_name;
    }
}

/// Returns the benign-default SCALE bytes for an
/// `AllocateAndReturnByCodec<Result<T, LedgerApiError>>` stub: `Err` variant
/// tag (`0x01`) followed by a zero byte. The exact `LedgerApiError` variant
/// encoded here doesn't matter — what matters is that the runtime decodes
/// `Err(_)` and surfaces a controlled error rather than interpreting random
/// bytes as a successful payload.
///
/// This is only a Phase 1 stand-in. Real implementations must SCALE-encode
/// the actual Midnight types from `midnight-ledger`.
#[cfg_attr(not(feature = "midnight"), allow(dead_code))]
pub(crate) fn default_err_scale() -> Vec<u8> {
    vec![0x01, 0x00]
}

/// Returns the benign-default SCALE bytes for a plain `Vec<u8>` return
/// (e.g. `get_version`): a single zero byte, the SCALE compact encoding of
/// length 0.
#[cfg_attr(not(feature = "midnight"), allow(dead_code))]
pub(crate) fn default_empty_vec_scale() -> Vec<u8> {
    vec![0x00]
}
