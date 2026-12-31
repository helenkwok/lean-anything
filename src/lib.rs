//! Deterministic tooling for formalizing documents into verified Lean 4 models.
//!
//! The host coding agent is the language model. This crate owns ingestion,
//! the persistent Lean LSP session, Lake builds, faithfulness audits, and the
//! `gate` contract. Every inspection result is an [`Evidence`] record.

pub mod accounting;
pub mod audit;
pub mod commands;
pub mod conversion_check;
pub mod dmn;
pub mod doclang;
pub mod docling_bridge;
pub mod docling_document;
pub mod error;
pub mod evidence;
pub mod formalization;
pub mod formats;
pub mod ingest;
pub mod init;
pub mod kinds;
pub mod lake;
pub mod lean_lsp;
pub mod location;
pub mod mcp;
pub mod records;
pub mod scan;
pub mod second_reading;
mod table;
pub mod verify;
pub mod workspace;

pub use error::Error;
pub use evidence::Evidence;

pub const VERSION: &str = env!("CARGO_PKG_VERSION");
pub const EVIDENCE_SCHEMA: &str = "lean-anything.evidence/v0.1";
pub const MANIFEST_SCHEMA: &str = "lean-anything.ingest/v0.1";
pub const FORMALIZATION_SCHEMA: &str = "lean-anything/v0.1";
pub const PINNED_TOOLCHAIN: &str = "leanprover/lean4:v4.37.0";
/// Mathlib release whose `lean-toolchain` is [`PINNED_TOOLCHAIN`].
pub const MATHLIB_REV: &str = "v4.37.0";
pub const PROFILE_CORE: &str = "core";
pub const PROFILE_MATHLIB: &str = "mathlib";
pub const STANDARD_AXIOMS: &[&str] = &["propext", "Classical.choice", "Quot.sound"];
