// Copyright (C) Jörg Schröder
//! The installation orchestration — the translation of the confirmed
//! plan into the exact verb sequence, executed on a dedicated worker
//! thread against the real helper, with every step reported to the
//! UI through the main-context channel.
//!
//! The sequence is the production path — install the live system as
//! tested, subtract what the user deselected, add what the medium
//! carries beyond the image: partition → (luks) → format → mount →
//! mount squashfs → copy → unmount source → fstab → identity →
//! users → network carry-over → removal pass → (updates) →
//! driver/kernel/software
//! medium packages → initramfs → bootloader → unmount. No step is
//! skipped, no step is improvised — the order exists because each
//! step's output is the next step's input.

use buri::config::types::DistributionConfig;

use crate::ui::state::SharedState;

mod additions;
mod disk_layout;
mod plan;
mod sequence;

/// Messages from the worker thread to the UI — every state the
/// progress page can display.
#[derive(Debug)]
pub enum UiMessage {
    /// A new step begins — partition, copy, bootloader...
    Step(String),
    /// One completed step, appended to the log.
    Log(String),
    /// Copy progress — permille and the engine's own detail line,
    /// exactly as the wire protocol carries them.
    CopyProgress { permille: u16, detail: String },
    /// The installation finished successfully.
    Success,
    /// The installation failed — the honest error text.
    Failure(String),
}

/// The sender half handed to the worker — std mpsc, the established
/// house pattern (liera-welcome): the UI polls with a main-context
/// timeout, no glib-specific channel machinery involved.
pub type UiSender = std::sync::mpsc::Sender<UiMessage>;

/// One verb call with UI reporting, shared by the sequence and the
/// additions chapter — progress events stream into the channel, and
/// a helper error becomes the honest failure text. One implementation
/// for both, because two copies of a reporting mechanism diverge
/// exactly when it matters.
pub(super) fn call(
    client: &mut buri::client::client::HelperClient,
    verb: buri::protocol::verb::Verb,
    sender: &UiSender,
) -> Result<serde_json::Value, String> {
    client
        .call_with_events(&verb, &mut |event| {
            if let buri::protocol::message::EventKind::Progress { permille, detail } = event {
                let _ = sender.send(UiMessage::CopyProgress {
                    permille: *permille,
                    detail: detail.clone(),
                });
            }
        })
        .map(|answer| answer.result)
        .map_err(|e| format!("{e}"))
}

/// Start the installation — spawns the worker thread. The wizard's
/// state is read once into an owned snapshot; the thread never
/// touches shared UI state again. The distribution configuration
/// travels as the owned resolution source.
pub fn start_installation(
    state: SharedState,
    config: std::rc::Rc<DistributionConfig>,
    sender: UiSender,
) {
    let snapshot = match plan::build_plan_snapshot(&state, &config) {
        Ok(s) => s,
        Err(message) => {
            let _ = sender.send(UiMessage::Failure(message));
            return;
        }
    };
    std::thread::spawn(move || {
        let outcome = sequence::run_installation(&snapshot, &sender);
        if let Err(message) = outcome {
            let _ = sender.send(UiMessage::Failure(message));
        } else {
            let _ = sender.send(UiMessage::Success);
        }
    });
}
