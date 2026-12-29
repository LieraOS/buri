// Copyright (C) Jörg Schröder
//! The declarative install plan — the single artifact the wizard
//! produces and the helper validates and executes.
//!
//! Design contract (DESIGN.md section 3): the plan is complete before
//! execution begins, it is validated twice (UI-side for feedback,
//! helper-side authoritatively), and nothing destructive runs before
//! validation passed AND the user confirmed the summary. Because the
//! plan is plain data, tests drive the helper with synthetic plans —
//! no UI needed for end-to-end verification.

pub mod types;
pub mod validate;
