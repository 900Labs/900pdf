//! Utility modules for the 900PDF application.
//!
//! This crate-level module aggregates cross-cutting helpers that are used
//! throughout the codebase but do not belong to any single domain layer.
//!
//! # Sub-modules
//!
//! - [`base64`] — Internal standard Base64 helpers for PNG payloads.
//! - [`error`] — Defines [`error::AppError`] and the [`error::AppResult`] type
//!   alias that are used by every other module in the crate.

pub mod base64;
pub mod error;
