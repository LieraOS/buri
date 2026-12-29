// Copyright (C) Jörg Schröder
//! Wire protocol between the buri UI process and the buri-helper
//! privileged worker.
//!
//! Transport: the private stdin/stdout pipe pair created when the UI
//! spawns the helper. Encoding: newline-delimited JSON, one object per
//! line, hard length cap enforced in `frame`. Because serde drives the
//! decoding, any line that does not describe a known verb with
//! well-typed arguments is rejected before it reaches a dispatcher —
//! the closed verb set is enforced structurally at the protocol edge,
//! not by convention inside the verbs.

pub mod frame;
pub mod message;
pub mod verb;
