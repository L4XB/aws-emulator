// SPDX-License-Identifier: CC0-1.0

//! The MULTI-DOCUMENT TRANSACTIONS one session may run: writes that stay invisible to every
//! other reader until the transaction commits, and that are discarded when it aborts.
//!
//! A client starts one by sending a write with `startTransaction` beside the logical session id
//! (`lsid`) and the transaction number (`txnNumber`) it belongs to, with `autocommit: false`;
//! every later command of the same transaction carries that pair, and the transaction ends with
//! `commitTransaction` or `abortTransaction` on the `admin` database.
//!
//! WHAT a transaction is here: a volume of the cluster's documents as they were when it started
//! ([`documents::Volume::snapshot`]), which the transaction reads and writes alone. So a
//! reader outside it — another session, or the same one outside the transaction — sees the
//! cluster's own volume, untouched, for as long as the transaction is open. That is the
//! isolation the engine gives a transaction: it reads the documents as of the instant it
//! started, plus its own writes.
//!
//! COMMITTING replays the writes the transaction took onto the cluster's volume, in the order
//! it took them ([`documents::Volume::commit_journal`]), because its own volume recorded each
//! of them as it landed ([`super::change_streams`], whose log is that journal). So a commit
//! lands exactly the writes the transaction did and nothing of the documents it merely read,
//! which is what leaves a write another session committed meanwhile in place. ABORTING drops
//! the volume, and with it every write the transaction took.
//!
//! What a transaction may NOT do is what the engine does not run inside one: a command that
//! changes the SHAPE of the cluster rather than its documents (creating or dropping a
//! collection, an index or a database) and a change stream, each refused by name
//! ([`super::fault::not_supported_in_transaction`]) rather than served outside the
//! transaction's isolation.

use ::bson::{Bson, Document};

use super::documents;
use super::fault::{self, WireFault};
use super::query;

/// How many documents a cluster may hold for a transaction to be started over it.
///
/// CHOSEN as a process bound: a transaction reads the documents as of the instant it started,
/// which is a copy of them, so what one open transaction asks of this process is the size of
/// the volume it was started over. Sized at one collection's own ceiling
/// ([`documents::MAX_DOCUMENTS_PER_COLLECTION`]), so a volume a transaction may be started over
/// is one this process can hold a second view of.
pub const MAX_TRANSACTION_SNAPSHOT_DOCUMENTS: usize = documents::MAX_DOCUMENTS_PER_COLLECTION;

/// What ONE command says about the transaction it belongs to.
#[derive(Debug, Clone, Default)]
pub struct Intent {
    /// `lsid`: the logical session the transaction belongs to.
    pub session: Option<Document>,
    /// `txnNumber`: which transaction of that session.
    pub number: Option<i64>,
    /// `autocommit`: `Some(false)` for a command inside a multi-document transaction.
    pub autocommit: Option<bool>,
    /// `startTransaction`: whether this command begins one.
    pub starting: bool,
}

impl Intent {
    /// Whether this command is part of a multi-document transaction, which is what
    /// `autocommit: false` says.
    #[must_use]
    pub fn in_transaction(&self) -> bool {
        self.autocommit == Some(false)
    }

    /// The transaction number it names, refusing a command inside a transaction that names
    /// none: a transaction is identified by its session and that number, so there is no
    /// transaction to join without it.
    fn number(&self) -> Result<i64, WireFault> {
        self.number.ok_or_else(|| {
            fault::invalid_options("autocommit is only allowed on a command carrying a txnNumber")
        })
    }
}

/// What one command says about the transaction it belongs to, as the command document carries
/// it.
pub fn intent(command: &Document) -> Result<Intent, WireFault> {
    let session = match command.get("lsid") {
        None | Some(Bson::Null) => None,
        Some(Bson::Document(lsid)) => Some(lsid.clone()),
        Some(_) => return Err(fault::failed_to_parse("lsid must be an object")),
    };
    let number = match command.get("txnNumber") {
        None | Some(Bson::Null) => None,
        Some(Bson::Int64(number)) => Some(*number),
        Some(Bson::Int32(number)) => Some(i64::from(*number)),
        Some(_) => return Err(fault::failed_to_parse("txnNumber must be a number")),
    };
    let autocommit = match command.get("autocommit") {
        None | Some(Bson::Null) => None,
        Some(value) => Some(query::truthy(value)),
    };
    let intent = Intent {
        session,
        number,
        autocommit,
        starting: command.get("startTransaction").is_some_and(query::truthy),
    };
    if intent.in_transaction() && intent.session.is_none() {
        return Err(fault::invalid_options(
            "autocommit is only allowed on a command carrying a session id",
        ));
    }
    Ok(intent)
}

/// WHERE one transaction has got to.
#[derive(Debug)]
enum State {
    /// Open: the documents it reads and writes, which is the cluster's volume as of the instant
    /// it started plus every write it has taken.
    Open(Box<documents::Volume>),
    /// Committed: its writes are on the cluster's volume, and a commit sent again is answered
    /// as the one that landed them.
    Committed,
    /// Aborted: its writes are gone.
    Aborted,
}

/// ONE transaction of one logical session.
#[derive(Debug)]
pub struct Transaction {
    /// The logical session it belongs to.
    session: Document,
    /// Which transaction of that session it is.
    number: i64,
    /// Where it has got to.
    state: State,
}

impl Transaction {
    /// The documents this transaction reads and writes, for a command inside it.
    pub fn workspace(&mut self) -> Option<&mut documents::Volume> {
        match &mut self.state {
            State::Open(volume) => Some(volume),
            State::Committed | State::Aborted => None,
        }
    }

    /// Whether `intent` names THIS transaction.
    fn named_by(&self, intent: &Intent) -> bool {
        intent.session.as_ref() == Some(&self.session) && intent.number == Some(self.number)
    }
}

/// Begin the transaction `intent` names, or carry on the one it names, leaving `held` the
/// transaction the command then runs inside.
///
/// `held` is the transaction the session has, which a START of a newer one implicitly ends —
/// as the engine does, a session running one transaction at a time. A command this refuses
/// leaves the transaction the session was running exactly as it was, so the client may carry
/// on with it or end it.
pub fn begin_or_continue(
    held: &mut Option<Transaction>,
    volume: &documents::Volume,
    intent: &Intent,
    command: &str,
) -> Result<(), WireFault> {
    let number = intent.number()?;
    let session = intent
        .session
        .clone()
        .ok_or_else(|| fault::invalid_options("a transaction needs a session id"))?;
    if !serves_in_transaction(command) {
        return Err(fault::not_supported_in_transaction(command));
    }
    let Some(running) = held.as_ref() else {
        // The session's first transaction, or one after the transaction it last ran.
        if !intent.starting {
            return Err(fault::no_such_transaction(number, None));
        }
        *held = Some(begin(volume, session, number)?);
        return Ok(());
    };
    let active = running.number;
    if active > number {
        return Err(fault::transaction_too_old(number, active));
    }
    if active < number {
        // A newer transaction on the same session ends the one before it, whose writes were
        // never committed and are therefore dropped with its volume.
        if !intent.starting {
            return Err(fault::no_such_transaction(number, Some(active)));
        }
        *held = Some(begin(volume, session, number)?);
        return Ok(());
    }
    if intent.starting {
        return Err(fault::transaction_already_started(number));
    }
    if !running.named_by(intent) {
        return Err(fault::no_such_transaction(number, Some(active)));
    }
    match running.state {
        State::Open(_) => Ok(()),
        State::Committed => Err(fault::transaction_committed(number)),
        State::Aborted => Err(fault::transaction_aborted(number)),
    }
}

/// One transaction over the cluster's documents as they are NOW.
fn begin(
    volume: &documents::Volume,
    session: Document,
    number: i64,
) -> Result<Transaction, WireFault> {
    let held = volume.document_count();
    if held > MAX_TRANSACTION_SNAPSHOT_DOCUMENTS {
        return Err(fault::over_capacity(format!(
            "this emulator starts a transaction over a cluster holding at most \
             {MAX_TRANSACTION_SNAPSHOT_DOCUMENTS} documents, and this one holds {held}"
        )));
    }
    Ok(Transaction {
        session,
        number,
        state: State::Open(Box::new(volume.snapshot())),
    })
}

/// `commitTransaction`: land the writes the transaction took on the cluster's volume, in the
/// order it took them.
///
/// A commit the volume cannot land leaves the transaction OPEN, so the client may ask again or
/// abort; a commit the client sends AGAIN once it has landed is answered as the one that landed
/// it, because a client that lost the reply must be able to ask once more without landing the
/// writes twice.
pub fn commit(
    held: &mut Option<Transaction>,
    volume: &mut documents::Volume,
    intent: &Intent,
) -> Result<Document, WireFault> {
    let number = intent.number()?;
    let Some(running) = held.as_mut() else {
        return Err(fault::no_such_transaction(number, None));
    };
    if !running.named_by(intent) {
        return Err(fault::no_such_transaction(number, Some(running.number)));
    }
    let landed = match &running.state {
        State::Open(workspace) => {
            volume.commit_journal(workspace)?;
            true
        }
        State::Committed => false,
        State::Aborted => return Err(fault::transaction_aborted(number)),
    };
    if landed {
        // The writes are on the cluster's volume now, so the transaction's own documents go.
        running.state = State::Committed;
    }
    Ok(Document::new())
}

/// `abortTransaction`: drop the writes the transaction took, which were never on the cluster's
/// volume.
pub fn abort(held: &mut Option<Transaction>, intent: &Intent) -> Result<Document, WireFault> {
    let number = intent.number()?;
    let Some(running) = held.as_mut() else {
        return Err(fault::no_such_transaction(number, None));
    };
    if !running.named_by(intent) {
        return Err(fault::no_such_transaction(number, Some(running.number)));
    }
    match running.state {
        State::Open(_) => {
            // The transaction's own volume goes here, and with it every write it took.
            running.state = State::Aborted;
            Ok(Document::new())
        }
        State::Committed => Err(fault::transaction_committed(number)),
        State::Aborted => Err(fault::transaction_aborted(number)),
    }
}

/// Whether a command is one the engine runs INSIDE a transaction.
///
/// What a transaction holds is the cluster's DOCUMENTS as of the instant it started, so a
/// command that changes the shape of the cluster rather than its documents — a collection, an
/// index, a database — is not one it can isolate, and neither is a change stream, which is a
/// cursor over what has already been committed. Each is refused by name rather than served
/// outside the transaction's isolation.
#[must_use]
pub fn serves_in_transaction(command: &str) -> bool {
    !matches!(
        command,
        "create"
            | "createIndexes"
            | "drop"
            | "dropDatabase"
            | "dropIndexes"
            | "listCollections"
            | "listDatabases"
            | "listIndexes"
            | "modifyChangeStreams"
    )
}
