// Copyright (C) Jörg Schröder
//! The verb implementations — one module per capability.
//!
//! Every verb validates its arguments, then executes whitelisted
//! tools through `exec`. A verb never parses free-form command lines
//! and never builds shell strings. The set of modules in this file is
//! the complete list of what the helper can do — adding a module is
//! the deliberate, review-visible act of extending the trusted base.

pub mod bootloader;
pub mod copy;
pub mod deb_bundle;
pub mod flatpak;
pub mod format;
pub mod fstab;
pub mod github_release;
pub mod gpt_guid;
pub mod hostname;
pub mod initramfs;
pub mod layout;
pub mod locale;
pub mod luks;
pub mod medium_debs;
pub mod mounts;
pub mod network;
pub mod partition;
pub mod ping;
pub mod probe;
pub mod remove;
pub mod reset;
pub mod software;
pub mod source;
pub mod update;
pub mod users;
