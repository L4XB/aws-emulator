// SPDX-License-Identifier: CC0-1.0

//! DIRECTORY TEARDOWN: what `DeleteDirectory` takes away, and the one fact the account keeps
//! about an id it HAD.
//!
//! The teardown is finished by the call that ordered it. By the time the operation
//! ([`crate::ops::delete_directory`]) hands its caller the id, this service has released
//! everything the directory was given: the network interfaces its servers answered on and the
//! domain controller security group they sat behind are deleted in the service that OWNS
//! them, and the entry the Directory Service DATA plane reads is dropped from the shared
//! inventory. Every call whose subject has to be a live directory is refused for the id from
//! that instant, it counts towards no directory limit, it serves no DNS — and it is not one
//! the account's reporting still names: `DescribeDirectories` answers the id the way it
//! answers any other id the account no longer holds.
//!
//! Why nothing of the teardown is left to the clock, while a create's build chain is: a
//! clock-owed stage stands for work whose outcome this service has not settled yet — a
//! directory's servers are still coming up, and until they are up every operation on the
//! directory is refused for the stage it is in. A delete settles its whole outcome inside the
//! call, there being nothing left to come up or fall over, so a stage between the answered
//! delete and the record going would gate nothing and would only hold back the first
//! reporting call a delete-and-wait client makes.
//!
//! What the delete leaves behind is a single FACT: that this account HAD the id
//! ([`ComAmazonawsDirectoryserviceDirectoryservice20150416State::remember_deleted_directory`]).
//! That is what makes a later reporting call FILTERED by the id an empty page rather than a
//! refusal, while an id this account was never issued stays refused — the distinction a
//! delete-and-wait client reads the END of its deletion off.
//!
//! Everything that describes nothing without the directory goes with its record: the
//! snapshots taken of it, the trusts it is one party to and the shares consumer accounts hold
//! on it.

use super::*;

/// What a directory's teardown has to release in the services that OWN the resources its
/// create was given, read off the record as it left service.
///
/// Why it is answered rather than left on the record: the hops into the owner of network
/// interfaces and security groups hold no lock on this store, so the delete takes the record
/// out of service under its own short-lived guard and carries these identifiers out with it.
#[derive(Debug)]
pub struct DirectoryTeardown {
    /// The directory the delete applied to, as this service stored the id.
    pub directory_id: String,
    /// The domain controller security group the create was given, or `None` for a directory
    /// that was given none.
    pub security_group_id: Option<String>,
    /// The network interfaces the directory's servers answered on, in subnet order.
    pub network_interface_ids: Vec<String>,
}

impl ComAmazonawsDirectoryserviceDirectoryservice20150416State {
    /// Take the directory `directory_id` away and answer what the caller must now release in
    /// the services that own it — or `None` when no directory is stored under that id, which
    /// is the caller's cue to refuse the request.
    ///
    /// THE one place a delete is recorded. The record leaves [`Self::directories`] with
    /// everything that describes nothing without it ([`Self::retire_directory`]); the id is
    /// remembered as one this account HAD, so a repeated delete finds nothing to delete and
    /// is refused the way a delete of an id that was never there is.
    pub fn tear_down_directory(&mut self, directory_id: &str) -> Option<DirectoryTeardown> {
        let directory = self.directories.get(directory_id)?;
        let teardown = DirectoryTeardown {
            directory_id: directory.directory_id.clone(),
            security_group_id: directory.provisioned_security_group_id().map(str::to_string),
            network_interface_ids: directory.provisioned_network_interface_ids(),
        };
        self.retire_directory(&teardown.directory_id);
        Some(teardown)
    }

    /// Take the record of the directory `directory_id` away, with everything that describes
    /// nothing without it.
    ///
    /// The alias index is deliberately NOT touched: an alias "cannot be deleted or reused",
    /// so it stays reserved against the id it was created for and a later `CreateAlias`
    /// asking for it is refused.
    ///
    /// The id itself is remembered, and nothing else of the directory: an account that HAD
    /// this directory is what makes a reporting call filtered by this id an empty result,
    /// while an id this account never had stays a refusal.
    fn retire_directory(&mut self, directory_id: &str) {
        let Some(directory) = self.directories.remove(directory_id) else {
            return;
        };
        self.remember_deleted_directory(directory_id, directory.seq);
        // A snapshot is a snapshot OF this directory, so it does not outlive it: real
        // Directory Service deletes a directory's snapshots with the directory ("all
        // snapshots of a directory are deleted when the directory is deleted"), and keeping
        // them would leave records naming an id no caller can resolve — and a store a
        // create/delete cycle could grow without end.
        self.snapshots
            .retain(|_, snapshot| snapshot.directory_id != directory_id);
        // A trust is the Amazon Web Services side of a relationship this directory is one
        // party to, so it does not outlive the directory either.
        self.trusts
            .retain(|_, trust| trust.directory_id != directory_id);
        // A directory share is the consumer account's handle on THIS directory, so it does
        // not outlive it either: keeping it would leave records naming an owner id no caller
        // can resolve.
        self.shared_directories
            .retain(|_, share| share.owner_directory_id != directory_id);
        // The SYSTEM assessment a hybrid create started FOR this directory is the service's
        // own record of that one build, so it does not outlive the directory either — and
        // nothing else would ever remove it: `DeleteADAssessment` serves only the
        // CUSTOMER ones ("you cannot delete system-initiated assessments"), so keeping it
        // would leave a record naming an id no caller can resolve, and a store a
        // create/delete cycle could grow without end. A CUSTOMER assessment is the caller's
        // own record and stays: it is one the caller started and can delete.
        self.assessments.retain(|_, assessment| {
            assessment.report_type != ASSESSMENT_REPORT_TYPE_SYSTEM
                || assessment.directory_id.as_deref() != Some(directory_id)
        });
    }
}
