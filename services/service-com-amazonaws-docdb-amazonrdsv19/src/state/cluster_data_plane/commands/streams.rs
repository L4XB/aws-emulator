// SPDX-License-Identifier: CC0-1.0

//! The commands that OPEN and read a change stream, and the one that decides which namespaces
//! publish one.
//!
//! A change stream is opened as a pipeline whose first stage is `$changeStream`, and read with
//! `getMore` on the cursor that answers: each batch is the changes committed since the batch
//! before it, in the order they were committed ([`super::change_streams`] holds them). Such a
//! cursor is never exhausted — a stream stays open over a collection that is not changing — so
//! its id stays non-zero and it is the client that ends it.
//!
//! On Amazon DocumentDB a namespace publishes its changes only once `modifyChangeStreams` has
//! turned them on for it, and `$listChangeStreams` reports the namespaces that have been.

use super::*;

/// `modifyChangeStreams`: turn the change streams of a namespace on or off.
///
/// An empty `collection` is every collection of the database, and an empty `database` with it
/// is every database of the cluster — which is what the command means by them. A collection
/// named without a database is no namespace, so it is refused rather than read as one.
pub(super) fn modify_change_streams(
    volume: &mut documents::Volume,
    command: &Document,
) -> Result<Document, WireFault> {
    let database = text_member(command, "database")?;
    let collection = text_member(command, "collection")?;
    let Some(enable) = command.get("enable") else {
        return Err(fault::failed_to_parse(
            "modifyChangeStreams needs enable, which says whether the namespace publishes its \
             changes",
        ));
    };
    if database.is_empty() && !collection.is_empty() {
        return Err(fault::bad_value(
            "modifyChangeStreams cannot name a collection without the database holding it",
        ));
    }
    volume
        .changes_mut()
        .enable(&database, &collection, query::truthy(enable))?;
    Ok(Document::new())
}

/// A string-valued member of a command, defaulting to the empty string.
fn text_member(command: &Document, member: &str) -> Result<String, WireFault> {
    match command.get(member) {
        None | Some(Bson::Null) => Ok(String::new()),
        Some(Bson::String(text)) => Ok(text.clone()),
        Some(_) => Err(fault::failed_to_parse(format!(
            "{member} must be a string"
        ))),
    }
}

/// `aggregate` whose first stage is `$changeStream`: open a stream over the changes the
/// cluster is committing, and answer the cursor a client reads them from.
///
/// WHAT it covers is what the command names: one collection, every collection of the database
/// the command was sent to (`aggregate: 1`), or every database of the cluster
/// (`allChangesForCluster`). WHERE it starts is the end of what has already been committed,
/// because a stream delivers what happens after it was opened — unless the client resumed it
/// after a token it was handed before, which is where that token's own change left off.
pub(super) fn open_change_stream(
    session: &mut Session,
    volume: &documents::Volume,
    database: &str,
    argument: &Bson,
    command: &Document,
    spec: &Document,
    stages: &[Bson],
) -> Result<Document, WireFault> {
    let scope = match argument {
        Bson::String(collection) => Scope::Collection {
            database: database.to_string(),
            collection: collection.clone(),
        },
        Bson::Int32(_) | Bson::Int64(_) | Bson::Double(_) => {
            match spec
                .get("allChangesForCluster")
                .is_some_and(query::truthy)
            {
                true => Scope::Cluster,
                false => Scope::Database {
                    database: database.to_string(),
                },
            }
        }
        _ => {
            return Err(fault::failed_to_parse(
                "aggregate needs a collection name, or 1 for a stream over a whole database",
            ))
        }
    };
    let stream = StreamCursor {
        scope,
        position: resumed_at(spec, volume)?,
        full_document: FullDocument::of(spec.get("fullDocument"))?,
        // Every stage after `$changeStream` is run over the events the stream delivers, which
        // is how a client filters or projects them.
        stages: stages.iter().skip(1).cloned().collect(),
    };
    let namespace = stream.scope.namespace();
    let batch_size = cursor_batch_size(command);
    change_stream_batch(session, volume, 0, stream, &namespace, batch_size, true)
}

/// WHERE a stream starts: after the token the client resumed it from, or after everything
/// already committed for a stream that named none.
fn resumed_at(spec: &Document, volume: &documents::Volume) -> Result<u64, WireFault> {
    for member in ["resumeAfter", "startAfter"] {
        let Some(token) = spec.get(member) else {
            continue;
        };
        let Bson::Document(token) = token else {
            return Err(fault::bad_value(format!(
                "{member} must be a resume token this endpoint handed over"
            )));
        };
        let Some(position) = change_streams::token_position(token) else {
            return Err(fault::bad_value(format!(
                "{member} is not a resume token this endpoint handed over"
            )));
        };
        return Ok(position);
    }
    Ok(volume.changes().newest_sequence())
}

/// The `batchSize` the `cursor` member of an `aggregate` asked for.
fn cursor_batch_size(command: &Document) -> usize {
    command
        .get_document("cursor")
        .ok()
        .and_then(|cursor| count_member(cursor, "batchSize").ok().flatten())
        .unwrap_or(DEFAULT_BATCH_SIZE)
}

/// One batch of a change stream, and the cursor document it is answered in.
///
/// `cursor_id` is the cursor this batch carries on — zero to mint one, which is what opening
/// the stream does. The cursor is kept open whether or not the batch carried anything: a
/// stream over a collection nothing is writing to delivers an empty batch, not the end of a
/// result.
pub(super) fn change_stream_batch(
    session: &mut Session,
    volume: &documents::Volume,
    cursor_id: i64,
    stream: StreamCursor,
    namespace: &str,
    batch_size: usize,
    first: bool,
) -> Result<Document, WireFault> {
    let mut stream = stream;
    let (events, position) = change_streams::next_events(volume, &stream, batch_size)?;
    stream.position = position;
    // The stages the client wrote after `$changeStream`, over the events of this batch, under
    // the same byte budget every pipeline command is held to ([`run_stages`]).
    let mut materialised = 0_usize;
    let events = run_stages(&stream.stages.clone(), events, &mut materialised)?;
    let cursor_id = match cursor_id {
        0 => {
            if session.cursors.len() >= MAX_OPEN_CURSORS {
                return Err(fault::over_capacity(format!(
                    "this emulator holds at most {MAX_OPEN_CURSORS} open cursors per connection"
                )));
            }
            let id = session.next_cursor_id;
            session.next_cursor_id += 1;
            id
        }
        held => held,
    };
    session.cursors.insert(
        cursor_id,
        Cursor {
            namespace: namespace.to_string(),
            remaining: std::collections::VecDeque::new(),
            stream: Some(stream),
        },
    );
    let batch: Vec<Bson> = events.into_iter().map(Bson::Document).collect();
    let member = match first {
        true => "firstBatch",
        false => "nextBatch",
    };
    Ok(::bson::doc! {
        "cursor": {
            "id": cursor_id,
            "ns": namespace,
            member: batch,
            // Where the stream has got to, which a client keeps so it can resume from here
            // even across a batch that carried no event of its own.
            "postBatchResumeToken": change_streams::resume_token(position),
        },
    })
}

/// `aggregate` whose first stage is `$listChangeStreams`: which namespaces publish their
/// changes, as `modifyChangeStreams` left them.
pub(super) fn list_change_streams(
    session: &mut Session,
    volume: &documents::Volume,
    stages: &[Bson],
    command: &Document,
) -> Result<Document, WireFault> {
    let listed: Vec<Document> = volume
        .changes()
        .enabled_namespaces()
        .into_iter()
        .map(|(database, collection)| {
            ::bson::doc! {
                "database": database,
                "collection": collection,
                "status": "enabled",
            }
        })
        .collect();
    let mut materialised = 0_usize;
    let listed = run_stages(&stages[1..], listed, &mut materialised)?;
    let namespace = format!("{ADMIN_DATABASE}.$cmd.aggregate");
    cursor_reply(
        session,
        &namespace,
        listed,
        cursor_batch_size(command),
        false,
        true,
    )
}
