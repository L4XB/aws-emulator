// SPDX-License-Identifier: CC0-1.0

//! Observing the build files a caller UPLOADED, and advancing the build they belong to.
//!
//! `CreateBuild` called without a storage location of its own "creates a new build resource
//! and also returns an Amazon S3 location with temporary access credentials[;] use the
//! credentials to manually upload your build files to the specified Amazon S3 location", and
//! `Build$Status` is `INITIALIZED` — "a new build has been defined, but no files have been
//! uploaded" — until those files are there, then `READY` — "the game build has been
//! successfully uploaded[;] you can now create new fleets for this build". So the upload is
//! the caller's own next step, and the status change that follows it is the service's: once
//! the files are at the location the build names, the service reads them and the build
//! becomes `READY` reporting their size, whether the files arrived at a location the caller
//! owns or at the one this service minted for the upload.
//!
//! That change is owed by the CLOCK from the moment the object landed — it was due at that
//! instant whether or not anybody asked about the build — so a read of a build materialises
//! it exactly as [`crate::state::ComAmazonawsGameliftGameliftState::tick`] materialises every
//! other change the clock has made due. What this module adds is the one thing a tick cannot
//! do: the files live in the object store of ANOTHER service, so whether they are there is a
//! question only a reach into that store answers.
//!
//! LOCK ORDER: the same discipline as every other reach of this service into another store
//! ([`crate::state::provision_build_upload_bucket`]) — this service's guard is taken and given
//! up again BEFORE the object store is read, and taken afresh to record what was read, so no
//! guard of one store is ever held while the other's is taken.

use ::std::time::SystemTime;

use crate::ops::types::S3Location;
use crate::state::{BuildRecord, BUILD_STATUS_INITIALIZED, WORKFLOW_DELAY};

/// Read the build files of every build still waiting for them, and owe each build whose files
/// are now there the status change that upload earns it.
///
/// A build is waiting while it is `INITIALIZED` with no change already owed to it
/// ([`BuildRecord::ready_at`]); a build whose files are at its storage location is handed the
/// bytes they hold and the instant its `READY` comes due, which the next tick materialises.
/// A build whose location still holds nothing keeps waiting, and so does one whose location
/// pins an object version that is not there: the service can only read a build's files where
/// they are.
///
/// Call it with NO guard of this service's store held (see the module docs), before the tick
/// that materialises what it owed.
pub fn settle_build_uploads<Eng: Send + Sync + 'static>(engine: &Eng, now: SystemTime) {
    let Some(state) = crate::state::service_state(engine) else {
        return;
    };
    // WHICH builds are waiting for their files, read and the guard given up before the object
    // store is reached.
    let awaiting: Vec<(String, S3Location)> = {
        let held = state.lock();
        held.builds
            .values()
            .filter(|build| build.is_awaiting_upload())
            .map(|build| (build.build_id.clone(), build.storage_location.clone()))
            .collect()
    };
    if awaiting.is_empty() {
        return;
    }
    // What the object store holds at each of those locations, with no guard of this service's
    // store held.
    let uploaded: Vec<(String, i64)> = awaiting
        .into_iter()
        .filter_map(|(build_id, location)| {
            crate::state::build_files_size(engine, &location).map(|size| (build_id, size))
        })
        .collect();
    if uploaded.is_empty() {
        return;
    }
    let mut held = state.lock();
    for (build_id, size) in uploaded {
        let Some(build) = held.builds.get_mut(&build_id) else {
            continue;
        };
        // Re-read under the fresh guard: a build the upload was observed for may have been
        // deleted, or already owed its change, while the guard was given up.
        if build.is_awaiting_upload() {
            build.uploaded_bytes = size;
            build.ready_at = Some(now + WORKFLOW_DELAY);
        }
    }
}

impl BuildRecord {
    /// Whether this build is still waiting for its files: `INITIALIZED` — "a new build has
    /// been defined, but no files have been uploaded" — with no status change already owed to
    /// it, which is the state an upload into its storage location moves it out of.
    #[must_use]
    pub fn is_awaiting_upload(&self) -> bool {
        self.status == BUILD_STATUS_INITIALIZED && self.ready_at.is_none()
    }
}

/// What `RequestUploadCredentials` answers when the build it names is past the upload those
/// credentials are for — the message of the modelled `InvalidRequestException` ("one or more
/// parameter values in the request are invalid").
///
/// Fixed text `"Cannot replace binary for "`, `" since it is already in "` and
/// `" status.  Please create a new Build."`, with the two parts the refusal is ABOUT as its
/// variable ones: the build the request named, and the status that build holds in this
/// service's state, which is why no upload is owed for it. The sentence states what the
/// credentials would have been FOR — replacing the build's binary — and closes with the repair,
/// because a build that has had its files keeps them: "after you upload build files to the
/// Amazon GameLift Servers Amazon S3 location, you can't update them" (`CreateBuild`).
///
/// The two sentences are separated by TWO spaces, which is the separator this refusal is
/// worded with: the whole sentence, spacing included, is fixed text, and only the build and
/// its status vary, so a caller matching the refusal to tell this cause of the modelled error
/// from the operation's others matches it exactly.
pub fn upload_credentials_refused_message(build_id: &str, status: &str) -> String {
    format!(
        "Cannot replace binary for {build_id} since it is already in {status} status.  Please \
         create a new Build."
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::BUILD_STATUS_READY;

    /// RULE: the refusal states what the credentials would have been for and names the build
    /// the request asked about and the status that build holds, in the service's own sentence,
    /// whose fixed text — the two-space separator between its two sentences included — is the
    /// same whatever the build and status are.
    ///
    /// The rows differ along what the sentence generalises over: the identifier of the build
    /// and the status it holds.
    #[test]
    fn the_refusal_names_the_build_and_the_status_it_holds() {
        // (case, the build, its status, the sentence)
        let rows = [
            (
                "a build whose files are there",
                "build-1111aaaa-2222-bbbb-3333-cccc4444dddd",
                BUILD_STATUS_READY,
                "Cannot replace binary for build-1111aaaa-2222-bbbb-3333-cccc4444dddd since it is \
                 already in READY status.  Please create a new Build.",
            ),
            (
                "a build in another status",
                "build-5555eeee-6666-ffff-7777-8888aaaa9999",
                "FAILED",
                "Cannot replace binary for build-5555eeee-6666-ffff-7777-8888aaaa9999 since it is \
                 already in FAILED status.  Please create a new Build.",
            ),
            (
                "a build named by a long identifier in a third status",
                "build-0000ffff-9999-8888-7777-6666eeee5555-0123456789abcdef",
                "FAILED",
                "Cannot replace binary for build-0000ffff-9999-8888-7777-6666eeee5555-\
                 0123456789abcdef since it is already in FAILED status.  Please create a new \
                 Build.",
            ),
        ];
        for (case, build_id, status, expected) in rows {
            let said = upload_credentials_refused_message(build_id, status);
            assert_eq!(
                said, expected,
                "case {case:?}: expected {expected:?}, got {said:?}"
            );
        }
    }

    /// RULE, stated as the invariant the wording carries rather than as whole sentences: the
    /// refusal is the fixed text with the build and the status filled in, so removing those
    /// two variable parts from it leaves exactly the same template for every build and status
    /// — including the TWO spaces that separate its two sentences.
    #[test]
    fn the_refusal_is_one_template_whatever_the_build_and_status() {
        // (case, the build, its status)
        let rows = [
            (
                "the status an uploaded build holds",
                "build-1111aaaa-2222-bbbb-3333-cccc4444dddd",
                BUILD_STATUS_READY,
            ),
            (
                "a build whose files never arrived",
                "build-5555eeee-6666-ffff-7777-8888aaaa9999",
                "FAILED",
            ),
            ("a short identifier", "build-a", BUILD_STATUS_READY),
        ];
        for (case, build_id, status) in rows {
            let said = upload_credentials_refused_message(build_id, status);
            let template = said.replace(build_id, "{}").replace(status, "{}");
            let expected = "Cannot replace binary for {} since it is already in {} status.  \
                            Please create a new Build.";
            assert_eq!(
                template, expected,
                "case {case:?}: expected {expected:?}, got {template:?} (message {said:?})"
            );
            assert!(
                said.contains("status.  Please"),
                "case {case:?}: expected two spaces between the sentences, got {said:?}"
            );
        }
    }
}
