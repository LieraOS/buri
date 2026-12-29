// Copyright (C) Jörg Schröder
//! Tool execution primitive — the single place the helper turns
//! validated verbs into running processes.
//!
//! There is deliberately exactly one such place: no verb ever builds
//! a `std::process::Command` itself, so the no-shell property has one
//! auditable home. Tools run through direct argument vectors; output
//! is captured for the caller to parse; non-zero exits are errors
//! carrying the tool's stderr, because a failed tool that only shows
/// in a log six phases later is how silent corruption is born.
use thiserror::Error;

/// How tool execution can fail — distinguished because callers react
/// differently to "tool missing" (environment broken) and "tool ran
/// and refused" (input or state rejected).
#[derive(Debug, Error)]
pub enum ExecError {
    /// The tool binary does not exist or cannot be started at all.
    #[error("cannot start {tool}: {source}")]
    Spawn {
        /// Name of the tool that failed to start.
        tool: String,
        /// Underlying I/O error.
        source: std::io::Error,
    },
    /// The tool ran and exited non-zero.
    #[error("{tool} failed ({status}): {stderr}")]
    Status {
        /// Name of the tool.
        tool: String,
        /// Exit status description.
        status: String,
        /// Captured standard error — the tool's own explanation.
        stderr: String,
    },
}

/// Captured output of a successful tool run.
pub struct ExecOutput {
    /// Standard output as bytes — parsers decide on encoding.
    pub stdout: Vec<u8>,
}

/// Run `tool` with the argument vector `args`, capture stdout, and
/// treat a non-zero exit as an error carrying stderr.
///
/// Never invoke this with any string that incorporates caller input
/// into the tool path — the path is always a fixed verb-owned constant.
pub fn run_capture(tool: &str, args: &[&str]) -> Result<ExecOutput, ExecError> {
    let output = std::process::Command::new(tool)
        .args(args)
        .stdin(std::process::Stdio::null())
        .output()
        .map_err(|source| ExecError::Spawn {
            tool: tool.to_string(),
            source,
        })?;
    if !output.status.success() {
        return Err(ExecError::Status {
            tool: tool.to_string(),
            status: output.status.to_string(),
            stderr: String::from_utf8_lossy(&output.stderr).trim().to_string(),
        });
    }
    Ok(ExecOutput {
        stdout: output.stdout,
    })
}
/// Run `tool` like `run_capture`, additionally feeding `stdin_bytes`
/// to its standard input — the primitive for tools scripted through
/// stdin like sfdisk, where a generated script replaces any interactive
/// use entirely.
pub fn run_stdin(tool: &str, args: &[&str], stdin_bytes: &[u8]) -> Result<ExecOutput, ExecError> {
    use std::io::Write;
    let mut child = std::process::Command::new(tool)
        .args(args)
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .map_err(|source| ExecError::Spawn {
            tool: tool.to_string(),
            source,
        })?;
    // Writing stdin before waiting is required: the tool cannot finish
    // (and thus cannot be wait()ed) while its input pipe is still open.
    // A write failure here is not itself fatal information: it means the
    // tool exited without reading everything — a rejection the exit
    // status below reports precisely, stderr included.
    if let Some(mut pipe) = child.stdin.take() {
        let _ = pipe.write_all(stdin_bytes);
    }
    let output = child
        .wait_with_output()
        .map_err(|source| ExecError::Spawn {
            tool: tool.to_string(),
            source,
        })?;
    if !output.status.success() {
        return Err(ExecError::Status {
            tool: tool.to_string(),
            status: output.status.to_string(),
            stderr: String::from_utf8_lossy(&output.stderr).trim().to_string(),
        });
    }
    Ok(ExecOutput {
        stdout: output.stdout,
    })
}
