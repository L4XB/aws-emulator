// SPDX-License-Identifier: CC0-1.0

//! The TRANSACTION one connection may have open: `MULTI`, the commands queued inside the
//! block, and the `EXEC` or `DISCARD` that ends it.
//!
//! A transaction is per CONNECTION, not per keyspace: `MULTI` opens a block on the session
//! that sent it, every command sent after that is QUEUED rather than run — answered `+QUEUED`
//! — and `EXEC` runs the queued commands in the order they were queued, answering one element
//! per command, each being that command's own reply. `DISCARD` throws the block away without
//! running anything.
//!
//! A command the session REFUSES while a block is open (one the server does not have, one
//! given the wrong number of arguments, one the session's user may not run, one whose keys it
//! may not reach) is answered its own refusal and marks the block: its `EXEC` then runs
//! nothing and answers the engine's own `EXECABORT`, because a client that was told its
//! command would be queued and was not must not have the rest of the block run without it.
//!
//! The session owns the state ([`Transaction`]) and this owns the state MACHINE, so the two
//! planes that serve this engine queue, abort and run a block by the same rules.
//!
//! # Bounds
//!
//! A block grows with what a client sends, so both of its directions have a ceiling the
//! client cannot lift: [`MAX_QUEUED_COMMANDS`] commands and [`MAX_QUEUED_BYTES`] of them. A
//! command past either is answered the engine's own out-of-memory error and marks the block,
//! so the connection is told its transaction cannot be run rather than being served a
//! truncated one.

use super::resp_frame::Reply;

/// How many commands one transaction may hold.
pub const MAX_QUEUED_COMMANDS: usize = 1_000;

/// How many bytes the commands of one transaction may carry in total.
pub const MAX_QUEUED_BYTES: usize = 1024 * 1024;

/// The transaction state of one connection: whether a block is open, what it holds, and
/// whether anything the client sent into it was refused.
#[derive(Debug, Default)]
pub struct Transaction {
    open: bool,
    /// Whether a command the client sent into the open block was refused, which is what makes
    /// its `EXEC` abort.
    failed: bool,
    queued: Vec<Vec<Vec<u8>>>,
    bytes: usize,
}

/// What an `EXEC` found: no block at all, a block something was refused in, or the commands to
/// run.
#[derive(Debug)]
pub enum Pending {
    WithoutMulti,
    Aborted,
    Queued(Vec<Vec<Vec<u8>>>),
}

impl Transaction {
    /// Whether a block is open, so the next command is queued rather than run.
    pub fn is_open(&self) -> bool {
        self.open
    }

    /// `MULTI`: open a block. A block cannot be opened inside one, which the engine answers
    /// with an error of its own and without ending the block already open.
    pub fn begin(&mut self) -> Reply {
        if self.open {
            return Reply::Error("ERR MULTI calls can not be nested".to_string());
        }
        self.open = true;
        self.failed = false;
        self.queued.clear();
        self.bytes = 0;
        Reply::ok()
    }

    /// Queue `arguments` in the open block, answered `+QUEUED` as the engine answers a command
    /// it has taken but not run.
    pub fn queue(&mut self, arguments: &[Vec<u8>]) -> Reply {
        let carries = arguments
            .iter()
            .map(Vec::len)
            .fold(0usize, usize::saturating_add);
        if self.queued.len() >= MAX_QUEUED_COMMANDS
            || self.bytes.saturating_add(carries) > MAX_QUEUED_BYTES
        {
            self.failed = true;
            return Reply::Error(
                "OOM command not allowed when used memory > 'maxmemory'.".to_string(),
            );
        }
        self.bytes = self.bytes.saturating_add(carries);
        self.queued.push(arguments.to_vec());
        Reply::Status("QUEUED".to_string())
    }

    /// Mark the open block as one whose `EXEC` must abort: a command the client believed it
    /// was queueing was refused instead. Nothing at all when no block is open.
    pub fn note_refusal(&mut self) {
        if self.open {
            self.failed = true;
        }
    }

    /// `DISCARD`: throw the open block away, running nothing.
    pub fn discard(&mut self) -> Reply {
        if !self.open {
            return Reply::Error("ERR DISCARD without MULTI".to_string());
        }
        self.forget();
        Reply::ok()
    }

    /// `EXEC`: close the block and hand back what is to be run.
    pub fn take(&mut self) -> Pending {
        if !self.open {
            return Pending::WithoutMulti;
        }
        let queued = std::mem::take(&mut self.queued);
        let failed = self.failed;
        self.forget();
        match failed {
            true => Pending::Aborted,
            false => Pending::Queued(queued),
        }
    }

    /// Forget any open block, which is what `RESET` does to the connection's transaction.
    pub fn forget(&mut self) {
        self.open = false;
        self.failed = false;
        self.queued.clear();
        self.bytes = 0;
    }
}

/// The engine's own answer to an `EXEC` of a block something was refused in.
pub fn abort_reply() -> Reply {
    Reply::Error("EXECABORT Transaction discarded because of previous errors.".to_string())
}

/// The engine's own answer to an `EXEC` sent with no block open.
pub fn exec_without_multi() -> Reply {
    Reply::Error("ERR EXEC without MULTI".to_string())
}

/// Whether the command `name` is QUEUED while a block is open, rather than acted on at once.
///
/// The commands that drive the block itself are acted on — a `MULTI` inside one is the nesting
/// error, an `EXEC` runs the block, a `DISCARD` throws it away and a `RESET` forgets it — and
/// so is the `QUIT` that ends the connection. Everything else a client sends into a block is
/// queued, which is what makes the block a block.
pub fn queued_rather_than_run(name: &str) -> bool {
    !matches!(name, "multi" | "exec" | "discard" | "reset" | "quit")
}
