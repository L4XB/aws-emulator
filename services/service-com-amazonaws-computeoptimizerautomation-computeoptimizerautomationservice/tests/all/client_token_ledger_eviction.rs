// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for WHICH client-token ledger entry an eviction forgets.
//!
//! The rule under test: every eviction from the bounded client-token ledger is
//! decided from each entry's OWN recording instant and the replay window of the
//! operation that recorded it — expiry eviction forgets every entry past its
//! own window wherever it sits, and the cap forgets the least recently recorded
//! entries — never from the order the entries arrived in, which is not expiry
//! order when two operations document different windows and is not recency
//! order once a token is recorded again.
//!
//! The rows span the class rather than one ledger: an expired entry at the
//! front, in the middle and at the back of arrival order; both windows this
//! service's members document (the 30 minutes
//! `AssociateAccountsRequest$clientToken` states and the window every other
//! member leaves unstated), each judged just inside and just past its own
//! bound; a ledger with nothing expired at all; the oldest entries of a FULL
//! ledger sitting at each end and in the middle of arrival order, with the cap
//! exceeded by one entry and by several; and the consequence the ledger exists
//! to prevent — a retry inside its own window, of a token the ledger recorded
//! again, served as a replay rather than applied a second time.
//!
//! The wire cases drive the service the way a client does — an awsJson1_0
//! `POST /` through the same router the emulator binary mounts, using the
//! harness [`crate::automation_rule_lifecycle`] owns. The AGE of a ledger entry
//! is set in the store, because no wire call can place one in the past and no
//! test may wait for a window to pass.

use std::collections::BTreeSet;
use std::sync::Arc;
use std::time::{Duration, SystemTime};

use serde_json::{json, Value};
use service_com_amazonaws_computeoptimizerautomation_computeoptimizerautomationservice::state;

use crate::account_association::stored_enrollment;
use crate::account_id_list_rules::reported_account_ids;
use crate::automation_rule_lifecycle::{call_ok, emulator_with_engine, minimal_rule};

/// A member account id matching `AccountId`'s modelled `^[0-9]{12}$` that is not
/// the calling account.
const MEMBER_A: &str = "111111111111";

/// The one operation whose token member documents a lifetime of its own — 30
/// minutes — and so the one whose entries expire on a different clock from
/// every other entry of the same ledger (`state::DOCUMENTED_IDEMPOTENCY_TTLS`).
const ASSOCIATE: &str = "AssociateAccounts";

/// A tokened operation whose member documents no lifetime, so its entries are
/// replayable for the service's own window (`state::DEFAULT_IDEMPOTENCY_TTL`).
const CREATE_RULE: &str = "CreateAutomationRule";

/// How far from a window's bound a case places a ledger entry. Generous slack in
/// both directions, so a case about what is inside or past a window never
/// depends on how fast the host runs between two calls.
const MARGIN: Duration = Duration::from_secs(60);

/// One seeded ledger entry: a token, the operation that recorded it — which is
/// what its replay window belongs to — and how old its record is.
#[derive(Debug, Clone)]
struct Entry {
    token: String,
    operation: &'static str,
    age: Duration,
}

impl Entry {
    fn new(token: impl Into<String>, operation: &'static str, age: Duration) -> Self {
        Self {
            token: token.into(),
            operation,
            age,
        }
    }

    /// Is this entry past its own replay window? The expectation is COMPUTED
    /// from the rule — the window belongs to the operation that recorded the
    /// entry — rather than listed per row.
    fn expired(&self) -> bool {
        self.age > state::idempotency_ttl(self.operation)
    }
}

/// Seed `entries` into the client-token ledger: each is recorded through the
/// ledger's own writer in the order given, and only then stamped with its age.
///
/// Recording first and ageing afterwards is what makes a row about the EVICTION
/// under test: while the entries are being recorded none of them is expired and
/// the ledger is not yet full, so nothing is evicted during the setup. Ageing an
/// entry is what the clock eventually does to every one of them, and no wire
/// call can do it.
fn seed_ledger(engine: &Arc<engine::InMemoryEngine>, entries: &[Entry]) {
    let service_state =
        state::service_state(&**engine).expect("the engine bears this service's state");
    let now = SystemTime::now();
    let mut guard = service_state.lock();
    for entry in entries {
        guard.record_token(
            Some(&entry.token),
            entry.operation,
            &format!("fingerprint-of-{}", entry.token),
            None,
        );
    }
    for entry in entries {
        let record = guard
            .idempotency
            .get_mut(&entry.token)
            .unwrap_or_else(|| panic!("the ledger holds the token {}", entry.token));
        record.recorded_at = now
            .checked_sub(entry.age)
            .expect("an age the clock can represent");
    }
}

/// Record `token` through the ledger's own writer, as a call of `operation`
/// does, leaving its recording instant at now.
fn record_now(engine: &Arc<engine::InMemoryEngine>, token: &str, operation: &'static str) {
    seed_ledger(engine, &[Entry::new(token, operation, Duration::ZERO)]);
}

/// Every token the ledger currently holds.
fn ledger(engine: &Arc<engine::InMemoryEngine>) -> BTreeSet<String> {
    let service_state =
        state::service_state(&**engine).expect("the engine bears this service's state");
    let held = service_state.lock().idempotency.keys().cloned().collect();
    held
}

/// `request` with `token` as its `clientToken`.
fn with_token(request: &Value, token: &str) -> Value {
    let mut tokened = request.clone();
    tokened["clientToken"] = json!(token);
    tokened
}

/// The ledgers an expiry case seeds, each `(what a failing assertion calls it,
/// the entries in the order they arrive)`.
///
/// The ages are written against each entry's own window, so a row says WHERE the
/// expired entries sit relative to the live ones without depending on the
/// windows' numbers.
fn expiry_cases() -> Vec<(&'static str, Vec<Entry>)> {
    let documented = state::idempotency_ttl(ASSOCIATE);
    let undocumented = state::idempotency_ttl(CREATE_RULE);
    vec![
        (
            "an-expired-entry-behind-a-live-one",
            vec![
                Entry::new("live-undocumented", CREATE_RULE, undocumented - MARGIN),
                Entry::new("expired-documented", ASSOCIATE, documented + MARGIN),
            ],
        ),
        (
            "an-expired-entry-between-live-ones",
            vec![
                Entry::new("live-undocumented-older", CREATE_RULE, undocumented / 2),
                Entry::new("expired-documented", ASSOCIATE, documented + MARGIN),
                Entry::new("live-documented-newer", ASSOCIATE, documented - MARGIN),
            ],
        ),
        (
            "an-expired-entry-at-the-front",
            vec![
                Entry::new("expired-undocumented", CREATE_RULE, undocumented + MARGIN),
                Entry::new("live-documented", ASSOCIATE, documented - MARGIN),
            ],
        ),
        (
            "several-expired-entries-among-live-ones",
            vec![
                Entry::new("live-undocumented", CREATE_RULE, undocumented / 12),
                Entry::new("expired-documented-one", ASSOCIATE, documented + MARGIN),
                Entry::new("expired-undocumented", CREATE_RULE, undocumented + MARGIN),
                Entry::new("expired-documented-two", ASSOCIATE, undocumented - MARGIN),
                Entry::new("live-documented", ASSOCIATE, documented - MARGIN),
            ],
        ),
        (
            "nothing-expired-at-all",
            vec![
                Entry::new("live-undocumented", CREATE_RULE, undocumented - MARGIN),
                Entry::new("live-documented", ASSOCIATE, documented - MARGIN),
            ],
        ),
    ]
}

/// Expiry eviction forgets every entry past the window of the operation that
/// recorded it, wherever that entry sits among the entries that are still live.
///
/// The entries of one ledger expire on different clocks — the 30 minutes one
/// member documents and the window every other member leaves unstated — so the
/// expired entries are not a prefix of anything, and an entry recorded later can
/// be the one that has to go. Nothing live is forgotten with them.
#[tokio::test]
async fn expiry_eviction_forgets_every_entry_past_its_own_window_wherever_it_sits() {
    /// The token the wire call of each row records, which is what runs the
    /// ledger's eviction.
    const TRIGGER: &str = "the-call-that-evicts";

    for (case, entries) in expiry_cases() {
        let (router, engine) = emulator_with_engine();
        seed_ledger(&engine, &entries);

        call_ok(
            &router,
            ASSOCIATE,
            &with_token(&json!({"accountIds": [MEMBER_A]}), TRIGGER),
            case,
        )
        .await;

        let held = ledger(&engine);
        for entry in &entries {
            let window = state::idempotency_ttl(entry.operation);
            assert_eq!(
                held.contains(&entry.token),
                !entry.expired(),
                "case {case:?}: {} was recorded by {} {:?} ago and that operation's window is \
                 {window:?}, so the ledger must {} it; it holds {held:?}",
                entry.token,
                entry.operation,
                entry.age,
                if entry.expired() {
                    "have forgotten"
                } else {
                    "still hold"
                }
            );
        }
        assert!(
            held.contains(TRIGGER),
            "case {case:?}: the token this call recorded is live, so the ledger holds it; it \
             holds {held:?}"
        );
    }
}

/// Where the oldest entries of a full ledger sit in the order its entries
/// arrived.
#[derive(Debug, Clone, Copy)]
enum OldestAt {
    Front,
    Middle,
    Back,
}

/// The cap forgets the least recently recorded entries of the ledger, whatever
/// order its entries arrived in.
///
/// Each row fills the ledger to its cap with live entries of distinct ages,
/// places the oldest of them at one end or the middle of arrival order, and then
/// records further entries so the cap bites once per entry. What goes is the
/// oldest, and only the oldest.
#[test]
fn the_cap_forgets_the_least_recently_recorded_entries_whatever_order_they_arrived_in() {
    let cap = state::MAX_IDEMPOTENCY_ENTRIES;
    // Every seeded age is well inside the window `CREATE_RULE` records under, so
    // a row is about the cap alone: the oldest entries are old relative to the
    // others, not expired.
    let oldest_age = Duration::from_secs(10_000);
    assert!(
        oldest_age < state::idempotency_ttl(CREATE_RULE),
        "the setup's oldest entry must still be live, or the row would be about expiry"
    );

    for oldest_at in [OldestAt::Front, OldestAt::Middle, OldestAt::Back] {
        for over_cap in [1usize, 3] {
            let case = format!("{oldest_at:?}-oldest-over-the-cap-by-{over_cap}");
            let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());

            let oldest: Vec<Duration> =
                (0..over_cap).map(|index| oldest_age + Duration::from_secs(index as u64)).collect();
            let rest: Vec<Duration> = (0..cap - over_cap)
                .map(|index| Duration::from_secs(60 + index as u64))
                .collect();
            let arrival: Vec<Duration> = match oldest_at {
                OldestAt::Front => oldest.iter().chain(rest.iter()).copied().collect(),
                OldestAt::Middle => {
                    let (head, tail) = rest.split_at(rest.len() / 2);
                    head.iter()
                        .chain(oldest.iter())
                        .chain(tail.iter())
                        .copied()
                        .collect()
                }
                OldestAt::Back => rest.iter().chain(oldest.iter()).copied().collect(),
            };

            let entries: Vec<Entry> = arrival
                .iter()
                .enumerate()
                .map(|(position, age)| {
                    Entry::new(format!("entry-{position:04}"), CREATE_RULE, *age)
                })
                .collect();
            seed_ledger(&engine, &entries);
            assert_eq!(
                ledger(&engine).len(),
                cap,
                "case {case:?}: the setup fills the ledger to its cap of {cap} and evicts nothing"
            );

            let over: Vec<String> = (0..over_cap)
                .map(|index| format!("over-the-cap-{index:04}"))
                .collect();
            for token in &over {
                record_now(&engine, token, CREATE_RULE);
            }

            let held = ledger(&engine);
            assert_eq!(
                held.len(),
                cap,
                "case {case:?}: the ledger stays at its cap of {cap}, got {} entries",
                held.len()
            );
            for entry in &entries {
                let evicted = oldest.contains(&entry.age);
                assert_eq!(
                    held.contains(&entry.token),
                    !evicted,
                    "case {case:?}: {} is {:?} old, and the cap forgets the {over_cap} least \
                     recently recorded entries, so the ledger must {} it",
                    entry.token,
                    entry.age,
                    if evicted {
                        "have forgotten"
                    } else {
                        "still hold"
                    }
                );
            }
            for token in &over {
                assert!(
                    held.contains(token),
                    "case {case:?}: {token} was just recorded, so the cap must not forget it"
                );
            }
        }
    }
}

/// A token the ledger recorded AGAIN is as young as the call that recorded it,
/// so a full ledger keeps its slot and a retry under it inside its window is
/// still a replay — the one thing the client token exists to prevent happening
/// twice.
///
/// The entry under test arrives near the front of the ledger's arrival order and
/// is recorded again, over the wire, once its window has passed; the ledger is
/// then driven past its cap twice. What goes is the two least recently recorded
/// entries, and the retry under the re-recorded token associates nothing a
/// second time.
#[tokio::test]
async fn a_token_recorded_again_keeps_its_slot_when_the_cap_bites() {
    let (router, engine) = emulator_with_engine();
    let case = "recorded-again-then-over-the-cap";

    let retried = "recorded-again-after-its-window";
    let oldest = "the-least-recently-recorded-entry";
    let mut entries = vec![
        Entry::new(
            oldest,
            CREATE_RULE,
            state::idempotency_ttl(CREATE_RULE) - MARGIN,
        ),
        Entry::new(
            retried,
            ASSOCIATE,
            state::idempotency_ttl(ASSOCIATE) + MARGIN,
        ),
    ];
    let fillers = state::MAX_IDEMPOTENCY_ENTRIES - entries.len();
    for index in 0..fillers {
        entries.push(Entry::new(
            format!("filler-{index:04}"),
            CREATE_RULE,
            // Younger than both entries above, and each younger than the filler
            // before it, so arrival order and recency order agree until the
            // token above is recorded again.
            Duration::from_secs((fillers - index) as u64),
        ));
    }
    seed_ledger(&engine, &entries);
    assert_eq!(
        ledger(&engine).len(),
        state::MAX_IDEMPOTENCY_ENTRIES,
        "case {case:?}: the setup fills the ledger to its cap"
    );

    // Used afresh over the wire: its own window has passed, so this call is a
    // new association recorded under that token, as young as this call.
    let request = with_token(&json!({"accountIds": [MEMBER_A]}), retried);
    let associated = call_ok(&router, ASSOCIATE, &request, case).await;
    assert_eq!(
        reported_account_ids(&associated),
        vec![MEMBER_A.to_string()],
        "case {case:?}: a token past its window is unseen, so the association is served, got \
         {associated}"
    );

    // Removed again by a call carrying no token of this ledger, so the retry
    // below is judged by the ledger alone: a replay stores nothing, while a
    // token the ledger has forgotten associates the account a second time.
    call_ok(
        &router,
        "DisassociateAccounts",
        &json!({"accountIds": [MEMBER_A]}),
        case,
    )
    .await;
    let disassociated = stored_enrollment(&engine, MEMBER_A);

    // Two further tokened calls, so the cap bites twice.
    for (index, token) in ["over-the-cap-one", "over-the-cap-two"].iter().enumerate() {
        let mut rule = minimal_rule(&format!("ledger-cap-rule-{index}"));
        rule["clientToken"] = json!(token);
        call_ok(&router, CREATE_RULE, &rule, case).await;
    }

    let held = ledger(&engine);
    assert_eq!(
        held.len(),
        state::MAX_IDEMPOTENCY_ENTRIES,
        "case {case:?}: the ledger stays at its cap, got {} entries",
        held.len()
    );
    assert!(
        held.contains(retried),
        "case {case:?}: {retried} was recorded by the call above, so it is the ledger's YOUNGEST \
         entry and the cap must not forget it"
    );
    assert!(
        !held.contains(oldest),
        "case {case:?}: {oldest} is the least recently recorded entry, so it is the first the cap \
         forgets"
    );
    assert!(
        !held.contains("filler-0000"),
        "case {case:?}: filler-0000 is the next least recently recorded entry, so the second \
         eviction forgets it"
    );
    assert!(
        held.contains("filler-0001"),
        "case {case:?}: nothing younger than the two entries the cap forgot may be evicted"
    );

    // What the kept slot is FOR: the retry inside the window of the call that
    // recorded the token is a replay, so the association is not applied again.
    let replay = call_ok(&router, ASSOCIATE, &request, case).await;
    assert!(
        reported_account_ids(&replay).is_empty(),
        "case {case:?}: a replay stores nothing, so it reports the accounts the store holds as \
         associated, got {replay}"
    );
    let after = stored_enrollment(&engine, MEMBER_A);
    assert_eq!(
        (
            after.status.clone(),
            after.organization_rule_mode.clone(),
            after.last_updated_timestamp
        ),
        (
            disassociated.status.clone(),
            disassociated.organization_rule_mode.clone(),
            disassociated.last_updated_timestamp
        ),
        "case {case:?}: the retry must be a replay, so {MEMBER_A}'s stored configuration stays as \
         the disassociation left it ({disassociated:?}), got {after:?}"
    );
}
