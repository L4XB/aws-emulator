// SPDX-License-Identifier: CC0-1.0

//! The two business-plan transitions the CLOCK owes, checked on the store directly so
//! their result does not depend on how fast the host runs: a review whose instant has
//! passed approves the plan, and an `ACTIVE` plan whose end date has passed is
//! `COMPLETED` from that instant.
//!
//! The rest of the business plan surface is driven end to end over the wire, in this
//! crate's `tests/all/business_plans.rs`.

use std::time::{Duration, SystemTime};

use super::{
    BusinessPlanRecord, BusinessPlanSubmissionTaskRecord,
    ComAmazonawsPartnercentralaccountPartnercentralaccountState as PartnerCentralState,
    ANALYSIS_DOCUMENT_TEMPLATE, HISTORY_ACTOR_AWS, MAX_BUSINESS_PLAN_CATALOGS,
    MAX_SUBMISSION_TASKS_PER_PLAN, PLAN_ACTIVE, PLAN_COMPLETED, PLAN_DRAFT, PLAN_IN_REVIEW,
    SUBMISSION_REVIEW_SPAN, TASK_IN_PROGRESS, TASK_SUCCEEDED,
};

/// A stored plan of `catalog` with the id and status given, ending `ends_in` from now.
fn plan_record(catalog: &str, id: &str, status: &str, created_at: SystemTime) -> BusinessPlanRecord {
    BusinessPlanRecord {
        catalog: catalog.to_string(),
        id: id.to_string(),
        arn: super::business_plan_arn("us-east-1", catalog, id),
        name: format!("plan {id}"),
        ended_at: created_at,
        location: "GLOBAL".to_string(),
        analysis_document: ANALYSIS_DOCUMENT_TEMPLATE.to_string(),
        status: status.to_string(),
        created_at,
        updated_at: created_at,
        tags: Default::default(),
    }
}

/// A review whose instant has passed has finished, and finished when it fell due rather
/// than when someone looked: the task is `SUCCEEDED`, the plan is `ACTIVE`, and the
/// change is recorded as one AWS made.
#[test]
fn a_due_review_approves_the_plan() {
    let engine = ::engine::InMemoryEngine::new();
    let state = engine.state::<PartnerCentralState>();
    let mut state = state.lock();

    let now = SystemTime::now();
    let submitted_at = now - SUBMISSION_REVIEW_SPAN - Duration::from_secs(1);
    let mut plan = plan_record("AWS", "bp-0000000000001", PLAN_IN_REVIEW, submitted_at);
    // Far enough out that the plan does not also fall due for completion.
    plan.ended_at = now + Duration::from_secs(60 * 60);
    state
        .business_plans
        .insert((plan.catalog.clone(), plan.id.clone()), plan.clone());
    state.business_plan_submission_tasks.insert(
        (
            plan.catalog.clone(),
            plan.id.clone(),
            "bptask-0000000000001".to_string(),
        ),
        BusinessPlanSubmissionTaskRecord {
            catalog: plan.catalog.clone(),
            plan_id: plan.id.clone(),
            plan_arn: plan.arn.clone(),
            id: "bptask-0000000000001".to_string(),
            status: TASK_IN_PROGRESS.to_string(),
            started_at: submitted_at,
            ended_at: None,
            error_details: Vec::new(),
            review_due_at: submitted_at + SUBMISSION_REVIEW_SPAN,
        },
    );

    state.materialise_business_plan_transitions(now);

    let task = state
        .business_plan_submission_tasks
        .get(&(
            plan.catalog.clone(),
            plan.id.clone(),
            "bptask-0000000000001".to_string(),
        ))
        .expect("the task is stored")
        .clone();
    assert_eq!(
        task.status, TASK_SUCCEEDED,
        "a review whose instant has passed has finished, got {task:?}"
    );
    assert_eq!(
        task.ended_at,
        Some(task.review_due_at),
        "the task finished when the review fell due, not when someone looked: {task:?}"
    );
    let reviewed = state
        .business_plans
        .get(&(plan.catalog.clone(), plan.id.clone()))
        .expect("the plan is stored")
        .clone();
    assert_eq!(
        reviewed.status, PLAN_ACTIVE,
        "an approved plan is ACTIVE, got {reviewed:?}"
    );
    assert_eq!(
        reviewed.updated_at, task.review_due_at,
        "the plan changed when the review fell due: {reviewed:?}"
    );
    assert!(
        state
            .business_plan_history
            .values()
            .any(|entry| entry.changed_by == HISTORY_ACTOR_AWS),
        "the approval is recorded as a change AWS made"
    );
}

/// A plan whose end date passes while it is `ACTIVE` is `COMPLETED` from that instant,
/// whatever status it had before and whether or not anyone called. The table spans the
/// statuses a plan can hold when its end date passes.
#[test]
fn a_passed_end_date_completes_only_an_active_plan() {
    let engine = ::engine::InMemoryEngine::new();
    let state = engine.state::<PartnerCentralState>();
    let mut state = state.lock();

    let now = SystemTime::now();
    let ended_at = now - Duration::from_secs(30);
    let cases: &[(&str, &str, &str)] = &[
        // (case, status when the end date passed, status afterwards)
        ("an active plan", PLAN_ACTIVE, PLAN_COMPLETED),
        ("a draft", "DRAFT", "DRAFT"),
        ("one under review", PLAN_IN_REVIEW, PLAN_IN_REVIEW),
        ("a cancelled plan", "CANCELED", "CANCELED"),
        ("one already completed", PLAN_COMPLETED, PLAN_COMPLETED),
    ];

    for (index, (case, before, after)) in cases.iter().enumerate() {
        let id = format!("bp-000000000000{index}");
        let mut plan = plan_record("AWS", &id, before, ended_at - Duration::from_secs(60));
        plan.ended_at = ended_at;
        state
            .business_plans
            .insert((plan.catalog.clone(), plan.id.clone()), plan.clone());

        state.materialise_business_plan_transitions(now);

        let stored = state
            .business_plans
            .get(&(plan.catalog.clone(), plan.id.clone()))
            .expect("the plan is stored")
            .clone();
        assert_eq!(
            stored.status, *after,
            "case {case:?}: expected status {after}, got {stored:?}"
        );
        if before == after {
            assert_eq!(
                stored.updated_at, plan.updated_at,
                "case {case:?}: a plan that did not change keeps its UpdatedAt: {stored:?}"
            );
        } else {
            assert_eq!(
                stored.updated_at, ended_at,
                "case {case:?}: the plan changed when its end date passed: {stored:?}"
            );
        }
    }
}

/// One plan's submission tasks are bounded: past the ceiling the oldest FINISHED task is
/// dropped, and the open one is kept whatever its age — so repeating a Start/Cancel cycle
/// cannot grow the store without end.
#[test]
fn one_plans_submission_tasks_are_bounded_and_keep_the_open_one() {
    let engine = ::engine::InMemoryEngine::new();
    let state = engine.state::<PartnerCentralState>();
    let mut state = state.lock();

    let now = SystemTime::now();
    let plan = plan_record("AWS", "bp-0000000000001", PLAN_DRAFT, now);
    let other = plan_record("AWS", "bp-0000000000002", PLAN_DRAFT, now);
    for plan in [&plan, &other] {
        state
            .business_plans
            .insert((plan.catalog.clone(), plan.id.clone()), plan.clone());
    }

    // The oldest task of the bounded plan is the one still open, so the ceiling has to
    // drop a FINISHED task rather than the oldest record.
    let cycles = MAX_SUBMISSION_TASKS_PER_PLAN + 5;
    for index in 0..cycles {
        let started_at = now + Duration::from_secs(index as u64);
        state.record_business_plan_submission_task(BusinessPlanSubmissionTaskRecord {
            catalog: plan.catalog.clone(),
            plan_id: plan.id.clone(),
            plan_arn: plan.arn.clone(),
            id: format!("bptask-{index:013}"),
            status: if index == 0 {
                TASK_IN_PROGRESS.to_string()
            } else {
                TASK_SUCCEEDED.to_string()
            },
            started_at,
            ended_at: (index > 0).then_some(started_at),
            error_details: Vec::new(),
            review_due_at: started_at + SUBMISSION_REVIEW_SPAN,
        });
        // The other plan's one task must never be dropped by another plan's growth.
        if index == 0 {
            state.record_business_plan_submission_task(BusinessPlanSubmissionTaskRecord {
                catalog: other.catalog.clone(),
                plan_id: other.id.clone(),
                plan_arn: other.arn.clone(),
                id: "bptask-9999999999999".to_string(),
                status: TASK_SUCCEEDED.to_string(),
                started_at: now,
                ended_at: Some(now),
                error_details: Vec::new(),
                review_due_at: now + SUBMISSION_REVIEW_SPAN,
            });
        }
    }

    let held: Vec<String> = state
        .business_plan_submission_tasks
        .iter()
        .filter(|((catalog, plan_id, _), _)| catalog == &plan.catalog && plan_id == &plan.id)
        .map(|((_, _, task_id), _)| task_id.clone())
        .collect();
    assert_eq!(
        held.len(),
        MAX_SUBMISSION_TASKS_PER_PLAN,
        "expected the plan's tasks to stay within {MAX_SUBMISSION_TASKS_PER_PLAN}, got {} of them",
        held.len()
    );
    assert!(
        held.contains(&"bptask-0000000000000".to_string()),
        "the open task is kept whatever its age, got {held:?}"
    );
    assert!(
        !held.contains(&"bptask-0000000000001".to_string()),
        "the oldest finished task is the one dropped, got {held:?}"
    );
    assert!(
        held.contains(&format!("bptask-{:013}", cycles - 1)),
        "the newest task is kept, got {held:?}"
    );
    assert!(
        state.business_plan_submission_tasks.contains_key(&(
            other.catalog.clone(),
            other.id.clone(),
            "bptask-9999999999999".to_string()
        )),
        "one plan's growth does not drop another plan's tasks"
    );
}

/// The catalogs a caller can open business plan state in are bounded: a catalog already
/// held always has room, and a new one only while the ceiling is not met.
#[test]
fn the_catalogs_business_plan_state_is_held_in_are_bounded() {
    let engine = ::engine::InMemoryEngine::new();
    let state = engine.state::<PartnerCentralState>();
    let mut state = state.lock();

    let now = SystemTime::now();
    assert!(
        state.business_plan_catalog_has_room("AWS"),
        "an empty store has room for a first catalog"
    );

    for index in 0..MAX_BUSINESS_PLAN_CATALOGS {
        let catalog = format!("Catalog-{index}");
        assert!(
            state.business_plan_catalog_has_room(&catalog),
            "case {catalog}: expected room for catalog {index} of {MAX_BUSINESS_PLAN_CATALOGS}"
        );
        let plan = plan_record(&catalog, &format!("bp-{index:013}"), PLAN_DRAFT, now);
        state
            .business_plans
            .insert((plan.catalog.clone(), plan.id.clone()), plan);
    }

    assert!(
        !state.business_plan_catalog_has_room("One-Too-Many"),
        "a catalog past the ceiling has no room"
    );
    assert!(
        state.business_plan_catalog_has_room("Catalog-0"),
        "a catalog this store already holds always has room"
    );

    // A settings record is state for its catalog too, so it counts towards the same
    // ceiling.
    let mut fresh = PartnerCentralState::default();
    for index in 0..MAX_BUSINESS_PLAN_CATALOGS {
        fresh.business_plan_settings.insert(
            format!("Settings-{index}"),
            super::BusinessPlanSettingsRecord {
                allow_aws_engagement: super::ENGAGEMENT_ENABLED.to_string(),
                updated_at: now,
            },
        );
    }
    assert!(
        !fresh.business_plan_catalog_has_room("One-Too-Many"),
        "settings records count towards the catalog ceiling"
    );
}
