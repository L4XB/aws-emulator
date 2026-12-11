// SPDX-License-Identifier: CC0-1.0

//! The LAYER RESOURCE: the layer itself, as distinct from the versions published under its
//! name.
//!
//! # Two things share one name
//!
//! `PublishLayerVersion` has always created a version under a layer NAME, and a name that only
//! ever had versions published under it has no layer resource of its own: the model says so in
//! the members a listing leaves out for one ("Not returned for layer versions that have no
//! parent layer", `LayersListItem$Description` and `$State`) and in what the reads of a layer
//! answer for such a name ("If the layer name has versions but no layer resource, `GetLayer`
//! returns `ResourceNotFoundException`"). `CreateLayer` is what creates the RESOURCE: the thing
//! that carries a description, a lifecycle state and the tags attribute-based access control is
//! decided on.
//!
//! So the two live on one record ([`LayerRecord`]): the versions as they always did, and the
//! resource in [`LayerRecord::resource`], which is `None` for a name that has versions and no
//! layer. Every answer about a layer resource is a projection of that record
//! ([`LayerRecord::resource_detail`], [`LayerRecord::listing_entry`]), so the create's answer,
//! a read, an update's answer and a listing entry all report one layer the same way.
//!
//! # The lifecycle this slice owns
//!
//! "The layer's `State` is `Pending` until the layer is ready. Use `GetLayer` to check when the
//! `State` is `Active`" (`CreateLayer`), and "The layer's `LastUpdateStatus` is `InProgress`
//! until the update finishes. Use `GetLayer` to check when the `LastUpdateStatus` is
//! `Successful`" (`UpdateLayer`). A delete is a third such window: "The layer enters the
//! `Deleting` state and might not be deleted immediately" (`DeleteLayer`).
//!
//! Each is owed by the CLOCK: the instant it becomes due is stored on the record
//! ([`LayerResourceRecord::materialize`]) and nothing sleeps for it, so a read reports the
//! state the clock already owed at the instant it was called and invents no change.

use super::*;

/// The `LayerState` values this slice moves a layer resource through, from the model's
/// `LayerState` enum (`Active | Deleting | Failed | Pending`).
///
/// `Failed` is the fourth value and is never entered here: a layer this emulator stood up is
/// stood up, so nothing makes one fail — which is why no report carries a `StateReason`
/// ([`LayerRecord::resource_detail`], where the member is "only when `State` is `Failed`").
pub const LAYER_STATE_PENDING: &str = "Pending";
/// See [`LAYER_STATE_PENDING`].
pub const LAYER_STATE_ACTIVE: &str = "Active";
/// See [`LAYER_STATE_PENDING`]. `DeleteLayer` is the one call that moves a layer into it, and
/// the layer leaves the store once its removal is due ([`LayerResourceRecord::is_removed_by`]).
pub const LAYER_STATE_DELETING: &str = "Deleting";

/// The `LayerStateFilter` value `ListLayers` names the layers that have no layer RESOURCE by:
/// "Use `None` to list only layers that have versions but no layer resource"
/// (`ListLayersRequest$States`). It is the one value of that filter which is not a
/// [`LAYER_STATE_PENDING`]-style state at all, because such a layer has no state to report.
pub const LAYER_STATE_FILTER_NONE: &str = "None";

/// How long after the call that opened a layer resource's transient window the move out of it
/// becomes due: `Pending` to [`LAYER_STATE_ACTIVE`] after a create, `InProgress` to
/// [`LAST_UPDATE_STATUS_SUCCESSFUL`] after an update, and the REMOVAL of a layer after a
/// delete.
///
/// An EMULATOR-CHOSEN span — how long Lambda takes over any of the three is not in the model —
/// sized like [`UPDATE_DELAY`] and for the same reason: each window is what a client POLLS,
/// so it has to outlast the call that opened it. A caller that reads the layer back as its
/// very next call still finds the `Pending` state the create answered with, the `InProgress`
/// status the update answered with and the `Deleting` state the delete answered with, together
/// with the refusals that go with them.
pub const LAYER_LIFECYCLE_SPAN: Duration = Duration::from_secs(3);

/// One LAYER RESOURCE: what `CreateLayer` created, as every read of the layer reports it.
///
/// A layer NAME that only has versions published under it carries none of this
/// ([`LayerRecord::resource`] is `None`): the description, the lifecycle and the tags belong
/// to the resource, which is why a listing leaves those members out for such a name and the
/// reads of a layer report it as a layer this account does not hold.
#[derive(Debug, Clone)]
pub struct LayerResourceRecord {
    /// `Description`: "A description of the layer", as the request that last stated one gave
    /// it; `None` for a layer nobody described, whose reports leave the member out rather
    /// than filling it with an empty value.
    pub description: Option<String>,
    /// The layer's `State`, one of the model's `LayerState` values.
    pub state: String,
    /// When the move from [`LAYER_STATE_PENDING`] to [`LAYER_STATE_ACTIVE`] becomes due; see
    /// [`Self::materialize`].
    pub active_due: SystemTime,
    /// The layer's `LastUpdateStatus`, once an update has been accepted on it. `None` until
    /// then: "`CreateLayer` doesn't return this value"
    /// (`CreateLayerResponse$LastUpdateStatus`), and a layer nobody has updated has had no
    /// last update.
    pub last_update_status: Option<String>,
    /// When the move from [`LAST_UPDATE_STATUS_IN_PROGRESS`] to
    /// [`LAST_UPDATE_STATUS_SUCCESSFUL`] becomes due, for the update in flight; see
    /// [`Self::materialize`].
    pub last_update_due: Option<SystemTime>,
    /// When the layer's REMOVAL becomes due, once a delete has been accepted on it: "The
    /// layer enters the `Deleting` state and might not be deleted immediately". `None` for a
    /// layer nobody has deleted; see [`Self::is_removed_by`].
    pub removal_due: Option<SystemTime>,
    /// `LastModified`: "The date and time that the layer was last modified", in the same
    /// ISO-8601 form as every other timestamp this service reports.
    pub last_modified: String,
    /// The tags of the layer, kept in key order: "You can add a description and tags to the
    /// layer. You can use tags with attribute-based access control (ABAC) to control access
    /// to the layer and its versions" (`CreateLayer`). The same set the three
    /// `/2017-03-31/tags/{Resource}` operations read and write for a layer ARN
    /// ([`resolve_resource_tags`]).
    pub tags: BTreeMap<String, String>,
}

impl LayerResourceRecord {
    /// The resource `CreateLayer` creates at `now`: `Pending`, with the description and tags
    /// the request stated, and no last update of its own.
    #[must_use]
    pub fn created(
        now: SystemTime,
        description: Option<String>,
        tags: BTreeMap<String, String>,
    ) -> Self {
        Self {
            description,
            state: LAYER_STATE_PENDING.to_string(),
            active_due: now + LAYER_LIFECYCLE_SPAN,
            last_update_status: None,
            last_update_due: None,
            removal_due: None,
            last_modified: iso8601(now),
            tags,
        }
    }

    /// Bring this resource up to whatever the clock has already made due.
    ///
    /// The only transitions it applies are the ones the clock owed at `now`: a layer that has
    /// finished being stood up becomes [`LAYER_STATE_ACTIVE`], and an update that has finished
    /// being applied becomes [`LAST_UPDATE_STATUS_SUCCESSFUL`]. Both would have been owed at
    /// the same instant even if nobody had called, so applying them on a read reports the
    /// truth rather than inventing a change. A layer being deleted stays [`LAYER_STATE_DELETING`]
    /// until its removal is due, which is the store's to apply ([`Self::is_removed_by`]).
    pub fn materialize(&mut self, now: SystemTime) {
        if self.state == LAYER_STATE_PENDING && now >= self.active_due {
            self.state = LAYER_STATE_ACTIVE.to_string();
        }
        if self.update_in_progress() && self.last_update_due.is_some_and(|due| now >= due) {
            self.last_update_status = Some(LAST_UPDATE_STATUS_SUCCESSFUL.to_string());
            self.last_update_due = None;
        }
    }

    /// Whether the clock has already made this layer's REMOVAL due, which is when the account
    /// stops holding it: "The layer enters the `Deleting` state and might not be deleted
    /// immediately."
    #[must_use]
    pub fn is_removed_by(&self, now: SystemTime) -> bool {
        self.removal_due.is_some_and(|due| now >= due)
    }

    /// Whether an update of this layer is still being applied, which is the window
    /// `UpdateLayer` opens: "The layer's `LastUpdateStatus` is `InProgress` until the update
    /// finishes."
    #[must_use]
    pub fn update_in_progress(&self) -> bool {
        self.last_update_status.as_deref() == Some(LAST_UPDATE_STATUS_IN_PROGRESS)
    }

    /// Whether this layer is in the state a change to it requires: "The layer must be in the
    /// `Active` state" (`UpdateLayer`), which a layer still being stood up, one being deleted
    /// and one with an update still in flight are all not.
    #[must_use]
    pub fn is_changeable(&self) -> bool {
        self.state == LAYER_STATE_ACTIVE && !self.update_in_progress()
    }

    /// Take the DESCRIPTION the request stated and open the update window on it: "Updates the
    /// description of an Lambda layer resource", whose `LastUpdateStatus` is `InProgress` until
    /// the clock makes the move to `Successful` due.
    ///
    /// What the member states is what the member's own documentation says it states: "If you
    /// don't specify a description, Lambda keeps the current one. To remove the description,
    /// specify an empty string" — so an absent member leaves the description where it is, and
    /// the empty string takes it off the layer rather than storing an empty one.
    pub fn begin_update(&mut self, now: SystemTime, description: Option<String>) {
        match description {
            None => {}
            Some(stated) if stated.is_empty() => self.description = None,
            Some(stated) => self.description = Some(stated),
        }
        self.last_update_status = Some(LAST_UPDATE_STATUS_IN_PROGRESS.to_string());
        self.last_update_due = Some(now + LAYER_LIFECYCLE_SPAN);
        self.last_modified = iso8601(now);
    }

    /// Put this layer into the model's `Deleting` state, which is the state the `DeleteLayer`
    /// that accepted its deletion ANSWERS, and record when its removal becomes due.
    ///
    /// "Lambda also deletes the permissions of each version and the tags of the layer", so the
    /// tags go with the accepted delete; the versions and their policies go with the record
    /// itself, once the removal the clock owes is due.
    pub fn begin_delete(&mut self, now: SystemTime) {
        self.state = LAYER_STATE_DELETING.to_string();
        self.removal_due = Some(now + LAYER_LIFECYCLE_SPAN);
        self.last_modified = iso8601(now);
        self.tags.clear();
    }
}

impl LayerRecord {
    /// The `GetLayerResponse` a read of this layer's RESOURCE answers, built entirely out of
    /// what is stored — or `None` for a name that has versions and no layer resource, which
    /// every read of a layer answers as a layer this account does not hold.
    ///
    /// This is the ONE projection of a layer resource: the create's answer, the update's and
    /// the delete's are each this report mapped into that operation's own output shape, so no
    /// operation echoes its request back and all four report one layer the same way.
    ///
    /// `StateReason` and `StateReasonCode` are "only when `State` is `Failed`", and
    /// `LastUpdateStatusReason` and `LastUpdateStatusReasonCode` "only when
    /// `LastUpdateStatus` is `Failed`" — neither state is one this slice enters, so neither
    /// pair is ever reported. `LastUpdateStatus` itself appears once an update has been
    /// accepted on the layer and not before: "`CreateLayer` doesn't return this value."
    #[must_use]
    pub fn resource_detail(&self) -> Option<GetLayerOutput> {
        let resource = self.resource.as_ref()?;
        Some(GetLayerOutput {
            layer_name: Some(self.name.clone()),
            layer_arn: Some(self.arn.clone()),
            description: resource.description.clone(),
            state: Some(resource.state.clone()),
            last_modified: Some(resource.last_modified.clone()),
            state_reason: None,
            state_reason_code: None,
            last_update_status: resource.last_update_status.clone(),
            last_update_status_reason: None,
            last_update_status_reason_code: None,
        })
    }

    /// The `LayersListItem` a `ListLayers` page reports for this layer, built entirely out of
    /// what is stored.
    ///
    /// `Description` and `State` belong to the layer RESOURCE, so both are left out for a name
    /// that has versions and no layer ("Not returned for layer versions that have no parent
    /// layer"), and `LatestMatchingVersion` is "the newest version of the layer. Not returned
    /// when the layer has no versions or is in the `Deleting` state."
    #[must_use]
    pub fn listing_entry(&self) -> LayersListItem {
        let deleting = self.resource_state() == Some(LAYER_STATE_DELETING);
        LayersListItem {
            layer_name: Some(self.name.clone()),
            layer_arn: Some(self.arn.clone()),
            description: self
                .resource
                .as_ref()
                .and_then(|resource| resource.description.clone()),
            state: self.resource_state().map(str::to_string),
            latest_matching_version: self
                .latest_held_version()
                .filter(|_| !deleting)
                .map(|latest| self.version_summary(latest)),
        }
    }

    /// This layer's `State`, or `None` for a name that has versions and no layer resource.
    #[must_use]
    pub fn resource_state(&self) -> Option<&str> {
        self.resource.as_ref().map(|resource| resource.state.as_str())
    }

    /// Whether this layer is one a `ListLayers` filtered to `states` reports: a layer whose
    /// own state the filter names, or — for [`LAYER_STATE_FILTER_NONE`] — a name that has
    /// versions and no layer resource.
    ///
    /// "Filters the list by layer state. Use `None` to list only layers that have versions but
    /// no layer resource. If you don't specify a state, the list includes every layer,
    /// including layers that have versions but no layer resource"
    /// (`ListLayersRequest$States`), so a request naming no state matches every layer.
    #[must_use]
    pub fn is_in_any_state(&self, states: Option<&[String]>) -> bool {
        let Some(states) = states else {
            return true;
        };
        let held = self.resource_state().unwrap_or(LAYER_STATE_FILTER_NONE);
        states.iter().any(|named| named == held)
    }

    /// Whether this record is reported by `ListLayers` at all, which is whether the account
    /// holds anything under the name: a layer RESOURCE, or a version still published under it.
    ///
    /// A name whose every version has been deleted and that has no layer resource is a name
    /// the account holds nothing under, so it is not listed — exactly as it was before a layer
    /// was a resource of its own.
    #[must_use]
    pub fn is_held(&self) -> bool {
        self.resource.is_some() || !self.versions.is_empty()
    }
}

impl ComAmazonawsLambdaAwsgirapiserviceState {
    /// Bring every layer up to whatever the clock has already made due, and drop the ones whose
    /// REMOVAL it made due: a layer deleted long enough ago is gone — it would have been gone at
    /// the same instant even if nobody had called — and with it the versions published under its
    /// name and the permissions of each, which the delete states it removes.
    pub fn materialize_layers(&mut self, now: SystemTime) {
        self.layers.retain(|_, layer| {
            layer
                .resource
                .as_ref()
                .is_none_or(|resource| !resource.is_removed_by(now))
        });
        for layer in self.layers.values_mut() {
            if let Some(resource) = layer.resource.as_mut() {
                resource.materialize(now);
            }
        }
    }

    /// The layer `name` in `region`, brought up to whatever the clock has already made due, for
    /// an operation that CHANGES it — or `None` when this Region holds no layer under the name.
    ///
    /// Every operation on a layer resource resolves it through here, so all of them report the
    /// same lifecycle state at the same instant.
    #[must_use]
    pub fn layer_at(
        &mut self,
        region: &str,
        name: &str,
        now: SystemTime,
    ) -> Option<&mut LayerRecord> {
        self.materialize_layers(now);
        self.layer_mut(region, name)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The instant the rows below are read against, and the spans either side of the window.
    fn at(seconds: u64) -> SystemTime {
        SystemTime::UNIX_EPOCH + Duration::from_secs(1_793_000_000 + seconds)
    }

    /// RULE: the move out of each transient window is owed by the CLOCK — it is applied at the
    /// instant it became due and not before, and nothing else about the record moves.
    #[test]
    fn a_layer_leaves_a_transient_window_exactly_when_the_clock_owes_it() {
        let opened = at(0);
        let span = LAYER_LIFECYCLE_SPAN.as_secs();
        // (case, how long after the call the read is made, the state and status it reports)
        let rows: &[(&str, u64, &str, Option<&str>)] = &[
            ("the instant the create returned", 0, LAYER_STATE_PENDING, None),
            ("a moment inside the window", span - 1, LAYER_STATE_PENDING, None),
            ("the instant the move is due", span, LAYER_STATE_ACTIVE, None),
            ("long after it is due", span * 10, LAYER_STATE_ACTIVE, None),
        ];
        for (case, elapsed, state, status) in rows {
            let mut record = LayerResourceRecord::created(opened, None, BTreeMap::new());
            record.materialize(at(*elapsed));
            assert_eq!(
                record.state, *state,
                "case {case:?}: expected the state {state:?}, got {:?}",
                record.state
            );
            assert_eq!(
                record.last_update_status.as_deref(),
                *status,
                "case {case:?}: expected the last update status {status:?}, got {:?}",
                record.last_update_status
            );
        }

        // The UPDATE window is the same clock, over the status instead of the state: a layer
        // already active reports `InProgress` until the move to `Successful` is due.
        let rows: &[(&str, u64, &str)] = &[
            ("the instant the update returned", 0, LAST_UPDATE_STATUS_IN_PROGRESS),
            ("a moment inside the window", span - 1, LAST_UPDATE_STATUS_IN_PROGRESS),
            ("the instant the move is due", span, LAST_UPDATE_STATUS_SUCCESSFUL),
            ("long after it is due", span * 10, LAST_UPDATE_STATUS_SUCCESSFUL),
        ];
        for (case, elapsed, status) in rows {
            let mut record = LayerResourceRecord::created(opened, None, BTreeMap::new());
            record.materialize(at(span));
            record.begin_update(at(span), Some("updated".to_string()));
            record.materialize(at(span + elapsed));
            assert_eq!(
                record.last_update_status.as_deref(),
                Some(*status),
                "case {case:?}: expected the last update status {status:?}, got {:?}",
                record.last_update_status
            );
            assert_eq!(
                record.state, LAYER_STATE_ACTIVE,
                "case {case:?}: an update does not move the layer's own state, got {:?}",
                record.state
            );
        }

        // The DELETE window is the removal the store applies: the layer reports `Deleting`
        // throughout it and is held no longer once the removal is due.
        let rows: &[(&str, u64, bool)] = &[
            ("the instant the delete returned", 0, false),
            ("a moment inside the window", span - 1, false),
            ("the instant the removal is due", span, true),
            ("long after it is due", span * 10, true),
        ];
        for (case, elapsed, removed) in rows {
            let mut record = LayerResourceRecord::created(opened, None, BTreeMap::new());
            record.begin_delete(opened);
            record.materialize(at(*elapsed));
            assert_eq!(
                record.state, LAYER_STATE_DELETING,
                "case {case:?}: expected the layer to stay in the deleting state, got {:?}",
                record.state
            );
            assert_eq!(
                record.is_removed_by(at(*elapsed)),
                *removed,
                "case {case:?}: expected removed={removed}, got {}",
                record.is_removed_by(at(*elapsed))
            );
        }
    }

    /// RULE: a state filter names the layers whose own state it lists, and `None` names the
    /// names that have versions and no layer resource; a request naming no state matches every
    /// layer.
    #[test]
    fn a_state_filter_names_the_layers_in_the_states_it_lists() {
        let now = at(0);
        let mut with_resource = LayerRecord {
            arn: layer_arn("us-east-1", "held"),
            region: "us-east-1".to_string(),
            name: "held".to_string(),
            latest_version: 0,
            versions: BTreeMap::new(),
            resource: Some(LayerResourceRecord::created(now, None, BTreeMap::new())),
        };
        let versions_only = LayerRecord {
            resource: None,
            ..with_resource.clone()
        };

        // (case, the states the request named, whether the layer with a resource matches,
        // whether the name with versions alone matches)
        let rows: &[(&str, Option<Vec<String>>, bool, bool)] = &[
            ("no state named at all", None, true, true),
            (
                "the state the layer is in",
                Some(vec![LAYER_STATE_PENDING.to_string()]),
                true,
                false,
            ),
            (
                "another state entirely",
                Some(vec![LAYER_STATE_ACTIVE.to_string()]),
                false,
                false,
            ),
            (
                "the no-resource filter",
                Some(vec![LAYER_STATE_FILTER_NONE.to_string()]),
                false,
                true,
            ),
            (
                "several states, one of them the layer's",
                Some(vec![
                    LAYER_STATE_DELETING.to_string(),
                    LAYER_STATE_PENDING.to_string(),
                ]),
                true,
                false,
            ),
            (
                "every value the filter admits",
                Some(vec![
                    LAYER_STATE_FILTER_NONE.to_string(),
                    LAYER_STATE_ACTIVE.to_string(),
                    LAYER_STATE_DELETING.to_string(),
                    "Failed".to_string(),
                    LAYER_STATE_PENDING.to_string(),
                ]),
                true,
                true,
            ),
        ];

        for (case, states, resourced, bare) in rows {
            let named = states.as_deref();
            assert_eq!(
                with_resource.is_in_any_state(named),
                *resourced,
                "case {case:?}: expected the layer resource to match={resourced}, got {}",
                with_resource.is_in_any_state(named)
            );
            assert_eq!(
                versions_only.is_in_any_state(named),
                *bare,
                "case {case:?}: expected the versions-only name to match={bare}, got {}",
                versions_only.is_in_any_state(named)
            );
        }

        // The state a filter is matched against is the one the record holds, so a layer that
        // has moved on is matched by its new state and not by its old one.
        if let Some(resource) = with_resource.resource.as_mut() {
            resource.materialize(at(LAYER_LIFECYCLE_SPAN.as_secs()));
        }
        assert!(
            with_resource.is_in_any_state(Some(&[LAYER_STATE_ACTIVE.to_string()])),
            "case \"after the activation\": expected the active filter to match, got {:?}",
            with_resource.resource_state()
        );
    }
}
