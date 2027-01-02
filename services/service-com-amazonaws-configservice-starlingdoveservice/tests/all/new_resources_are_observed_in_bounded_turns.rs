// SPDX-License-Identifier: CC0-1.0

//! What ONE observation of a resource type COSTS when the account holds resources Config has
//! not recorded yet.
//!
//! The rule under test: **what a Config read costs is set by what the request is about and
//! not by how much the account holds — so ONE observation of a whole resource type reads a
//! bounded number of resources whatever the account holds, the resources the inventory holds
//! no configuration item for taking turns
//! (`state::NEW_RESOURCES_READ_PER_OBSERVATION`) exactly as the already-recorded ones do
//! (`state::RESOURCES_REFRESHED_PER_OBSERVATION`), and the resources one observation did not
//! take are recorded by the observations that follow.**
//!
//! Why it matters: a resource's configuration item is read from the owning service one
//! resource at a time, so an observation that read every resource the inventory holds no item
//! for would cost as many reads as the account holds unrecorded resources. In an account
//! holding more than a handful that is more than the bound the observation is given, so the
//! observation is cut off BY that bound rather than finishing inside it: the read that
//! performed it spends the whole bound, the recording pass behind it spends its own, and the
//! account that is recording pays that cost on every pass for as long as it keeps recording —
//! which is a Config control plane a caller cannot drive at all, because every call it makes
//! waits behind an observation that never ends.
//!
//! Two readings of the same rule are pinned here:
//!
//! * the PLAN one observation is performed under, over the store itself, as a table whose
//!   rows differ along how many resources of the type the inventory holds NO item for —
//!   none, one, fewer than one observation reads, exactly that many, one more, and several
//!   times as many — where each row also checks that the observations which follow record the
//!   resources this one did not take;
//! * the whole path, over Config and Amazon S3 mounted on one engine, where the account holds
//!   several observations' worth of buckets Config has never recorded: every one of them is
//!   recorded, and a read about a NAMED bucket still answers for that bucket at once, because
//!   a read about named resources is bounded by what it named and by nothing else.
//!
//! Nothing here asserts on elapsed time: the cost is asserted as what one observation READS,
//! and every wait polls the CONDITION under a generous deadline.

use std::collections::BTreeSet;
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime};

use serde_json::json;
use service_com_amazonaws_configservice_starlingdoveservice::state::{
    service_state, ComAmazonawsConfigserviceStarlingdoveserviceState, DiscoveredResourceEntry,
    NEW_RESOURCES_READ_PER_OBSERVATION, RESOURCES_REFRESHED_PER_OBSERVATION,
    S3_BUCKET_RESOURCE_TYPE,
};

use crate::config_recorded_resource_compliance::Emulator;

/// How long a poll waits for the recording the clock owes. A pass falls due a fraction of a
/// second after the call that makes it due, and this account's buckets are recorded over as
/// many passes as their turns take, so this is many passes' worth of slack and not a span any
/// assertion depends on.
const RECORDED_DEADLINE: Duration = Duration::from_secs(120);

/// How long a poll waits between two reads.
const LOOK_AGAIN: Duration = Duration::from_millis(25);

/// The ids of `count` resources of one type, in the inventory's own ordering.
fn ids(prefix: &str, count: usize) -> Vec<String> {
    (0..count).map(|index| format!("{prefix}-{index:04}")).collect()
}

/// One resource of `resource_type` as the inventory holds it: the item a previous observation
/// recorded for it.
fn held_item(resource_id: &str, at: SystemTime) -> DiscoveredResourceEntry {
    DiscoveredResourceEntry {
        resource_type: S3_BUCKET_RESOURCE_TYPE.to_string(),
        resource_id: resource_id.to_string(),
        resource_name: Some(resource_id.to_string()),
        configuration: Some(r#"{"state":"recorded"}"#.to_string()),
        first_recorded_at: Some(at),
        last_recorded_at: Some(at),
        ..DiscoveredResourceEntry::default()
    }
}

/// Note that `recorded` now carries a configuration item, which is what the write behind an
/// observation does for every resource that observation READ.
fn note_recorded(
    store: &mut ComAmazonawsConfigserviceStarlingdoveserviceState,
    recorded: &BTreeSet<String>,
    at: SystemTime,
) {
    for resource_id in recorded {
        store.discovered_resources.insert(
            (S3_BUCKET_RESOURCE_TYPE.to_string(), resource_id.clone()),
            held_item(resource_id, at),
        );
    }
}

/// Which of `listed` ONE observation of the type reads, under the plan the store hands out —
/// asked in the order the type's own listing reports them, which is the order the observation
/// walks.
fn read_by_one_observation(
    store: &mut ComAmazonawsConfigserviceStarlingdoveserviceState,
    listed: &[String],
) -> BTreeSet<String> {
    let plan = store.plan_observation(S3_BUCKET_RESOURCE_TYPE, RESOURCES_REFRESHED_PER_OBSERVATION);
    listed
        .iter()
        .filter(|resource_id| plan.reads(resource_id))
        .cloned()
        .collect()
}

#[test]
fn one_observation_reads_a_bounded_number_of_the_resources_not_recorded_yet() {
    let at = SystemTime::UNIX_EPOCH + Duration::from_secs(1_700_000_000);
    // The rows span what the rule generalises over: how many resources of the type the
    // inventory holds NO configuration item for, against the number one observation reads.
    let cases: [(&str, usize); 6] = [
        ("an account holding nothing of the type", 0),
        ("one resource Config has not recorded yet", 1),
        (
            "fewer than one observation reads",
            NEW_RESOURCES_READ_PER_OBSERVATION - 1,
        ),
        (
            "exactly what one observation reads",
            NEW_RESOURCES_READ_PER_OBSERVATION,
        ),
        (
            "one more than it reads",
            NEW_RESOURCES_READ_PER_OBSERVATION + 1,
        ),
        (
            "several times what it reads",
            NEW_RESOURCES_READ_PER_OBSERVATION * 3 + 7,
        ),
    ];

    for (case, unrecorded) in cases {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let state = service_state(&*engine).expect("the test engine is the shared engine");
        let listed = ids("not-recorded", unrecorded);
        let mut store = state.lock();

        // What one observation reads of the resources the inventory holds no item for is
        // BOUNDED: at most what an observation reads, and all of them where the account holds
        // no more than that — so an account smaller than the bound is observed in full.
        let first = read_by_one_observation(&mut store, &listed);
        let expected = unrecorded.min(NEW_RESOURCES_READ_PER_OBSERVATION);
        assert_eq!(
            first.len(),
            expected,
            "case {case:?}: one observation reads at most \
             {NEW_RESOURCES_READ_PER_OBSERVATION} of the {unrecorded} resources the inventory \
             holds no item for, expected {expected}, got {}",
            first.len()
        );

        // And the ones it did not take are read by the observations that FOLLOW: each
        // observation records what it read, so the next one walks on to the resources still
        // carrying no item. Every resource of the type is therefore recorded within as many
        // observations as its turns take, rather than left for ever.
        let mut recorded = first;
        note_recorded(&mut store, &recorded, at);
        let observations = unrecorded.div_ceil(NEW_RESOURCES_READ_PER_OBSERVATION.max(1)) + 1;
        for _ in 0..observations {
            let read = read_by_one_observation(&mut store, &listed);
            note_recorded(&mut store, &read, at);
            recorded.extend(read);
        }
        let missed: Vec<&String> = listed
            .iter()
            .filter(|resource_id| !recorded.contains(*resource_id))
            .collect();
        assert!(
            missed.is_empty(),
            "case {case:?}: every one of the {unrecorded} resources is read within \
             {observations} further observations, got {} never read: {missed:?}",
            missed.len()
        );
    }
}

/// The ids `ListDiscoveredResources` reports for the bucket type, read as a client reads the
/// whole type.
async fn discovered(emulator: &Emulator, case: &str, request: &serde_json::Value) -> Vec<String> {
    let answered = emulator.config("ListDiscoveredResources", request).await;
    answered["resourceIdentifiers"]
        .as_array()
        .unwrap_or_else(|| panic!("case {case:?}: expected resourceIdentifiers in {answered}"))
        .iter()
        .filter_map(|identifier| identifier["resourceId"].as_str().map(ToString::to_string))
        .collect()
}

/// Every id the inventory reports for the bucket type, following the pages it hands out, so an
/// account holding more buckets than one page is read in full.
async fn every_discovered_bucket(emulator: &Emulator, case: &str) -> BTreeSet<String> {
    let mut reported: BTreeSet<String> = BTreeSet::new();
    let mut next_token: Option<String> = None;
    loop {
        let mut request = json!({ "resourceType": S3_BUCKET_RESOURCE_TYPE, "limit": 100 });
        if let Some(token) = &next_token {
            request["nextToken"] = json!(token);
        }
        let answered = emulator.config("ListDiscoveredResources", &request).await;
        reported.extend(
            answered["resourceIdentifiers"]
                .as_array()
                .unwrap_or_else(|| {
                    panic!("case {case:?}: expected resourceIdentifiers in {answered}")
                })
                .iter()
                .filter_map(|identifier| {
                    identifier["resourceId"].as_str().map(ToString::to_string)
                }),
        );
        next_token = answered["nextToken"].as_str().map(ToString::to_string);
        if next_token.is_none() {
            return reported;
        }
    }
}

#[tokio::test]
async fn every_bucket_of_an_account_is_recorded_over_the_observations_its_turns_take() {
    let case = "an account holding several observations' worth of unrecorded buckets";
    let emulator = Emulator::new();
    emulator.recording().await;

    // The account holds SEVERAL observations' worth of buckets Config has recorded nothing
    // for: one observation reads its turn's worth of them, and the passes that follow read
    // the rest.
    let held: Vec<String> = ids("bounded-new", NEW_RESOURCES_READ_PER_OBSERVATION * 3 + 7);
    for bucket in &held {
        emulator.create_bucket(bucket, &[]).await;
    }

    // A read about a NAMED bucket is bounded by what it named and by nothing else, so it
    // answers for that bucket at once however much of the account is still unrecorded.
    let newcomer = held[held.len() - 1].clone();
    let named = discovered(
        &emulator,
        case,
        &json!({ "resourceType": S3_BUCKET_RESOURCE_TYPE, "resourceIds": [newcomer] }),
    )
    .await;
    assert_eq!(
        named,
        vec![newcomer.clone()],
        "case {case:?}: the read about {newcomer:?} must report it, got {named:?}"
    );

    // And every bucket of the account is recorded: what one observation did not take is taken
    // by the observations that follow, so the inventory converges on the whole account.
    let deadline = Instant::now() + RECORDED_DEADLINE;
    loop {
        let reported = every_discovered_bucket(&emulator, case).await;
        let missing: Vec<&String> = held
            .iter()
            .filter(|bucket| !reported.contains(*bucket))
            .collect();
        if missing.is_empty() {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected every one of the {} buckets to be recorded over the \
             observations their turns take, got {} still missing: {missing:?}",
            held.len(),
            missing.len()
        );
        tokio::time::sleep(LOOK_AGAIN).await;
    }
}
