// SPDX-License-Identifier: CC0-1.0

//! Engine-local metadata updates from single S3 writes and deletes to a linked
//! file service. No object bytes, client identity or network transport cross here.

use std::{any::Any, sync::Arc, time::SystemTime};

/// The changes consumed by FSx for Lustre.
pub enum Change<'a> {
    Put {
        etag: &'a str,
        size: i64,
        modified: SystemTime,
    },
    Delete,
}

type Listener = Arc<dyn Fn(&str, &str, Change<'_>) + Send + Sync>;

#[derive(Default)]
struct Channel(Option<Listener>);

fn channel(engine: &dyn Any) -> Option<engine::ServiceState<Channel>> {
    engine
        .downcast_ref::<engine::InMemoryEngine>()
        .map(|e| e.state::<Channel>())
}

/// One listener per in-memory engine. It owns a handle to the file service,
/// without holding the engine or a reference to the source object store.
pub fn register(
    engine: &dyn Any,
    listener: impl Fn(&str, &str, Change<'_>) + Send + Sync + 'static,
) {
    if let Some(state) = channel(engine) {
        state.lock().0.get_or_insert_with(|| Arc::new(listener));
    }
}

/// Deliver in S3 mutation order. The receiver may only update local file
/// metadata synchronously and must never call back into S3 under this lock.
pub fn notify(engine: &dyn Any, bucket: &str, key: &str, event: Change<'_>) {
    if let Some(listener) = channel(engine).and_then(|state| state.lock().0.clone()) {
        listener(bucket, key, event);
    }
}
