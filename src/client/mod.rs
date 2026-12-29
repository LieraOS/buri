// Copyright (C) Jörg Schröder
//! The UI-side helper client — spawns the privileged helper and
//! speaks the wire protocol with it.
//!
//! This is the only place in the whole UI side that ever touches a
//! process. The wizard itself never executes anything: it asks this
//! client, the client asks the helper, the helper runs validated
//! tools. The blocking implementation here is the harness-grade core;
//! the GTK wizard will wrap it on a worker thread with a channel into
//! the main loop — the protocol logic does not change either way.

pub mod client;
