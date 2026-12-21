// SPDX-License-Identifier: CC0-1.0

//! Apply the configured policy only after the new version has been accepted.
//! https://docs.aws.amazon.com/elasticbeanstalk/latest/dg/applications-lifecycle.html

use super::ComAmazonawsElasticbeanstalkAwselasticbeanstalkserviceState as Store;
use crate::ops::types::{ApplicationVersionLifecycleConfig, S3Location};
use aws_smithy_types::DateTime;
use service_common::{iam_authorization::Decision, iam_role};
use smithy_server_runtime::OperationContext;

const DAY: i64 = 86_400;
const TEN_WEEKS: i64 = 70 * DAY;
const LIMIT: usize = 100;
const PRINCIPAL: &str = "elasticbeanstalk.amazonaws.com";

/// A snapshot identifies a particular creation of a label, even if the label is later reused.
#[derive(Clone, Debug, Eq, PartialEq)]
struct Candidate {
    label: String,
    sequence: u64,
    arn: String,
    delete_bundle: bool,
}

fn due(policy: &ApplicationVersionLifecycleConfig, age: i64, rank: usize) -> Option<bool> {
    let by_age = policy.max_age_rule.as_ref().filter(|r| {
        r.enabled
            && r.max_age_in_days
                .is_some_and(|days| days > 0 && age > i64::from(days) * DAY)
    });
    let by_count = policy.max_count_rule.as_ref().filter(|r| {
        r.enabled
            && r.max_count
                .is_some_and(|count| count > 0 && rank >= count as usize)
    });
    if by_age.is_none() && by_count.is_none() {
        return None;
    }
    Some(
        by_age
            .and_then(|r| r.delete_source_from_s3)
            .unwrap_or(false)
            || by_count
                .and_then(|r| r.delete_source_from_s3)
                .unwrap_or(false),
    )
}

fn protected(terminated: bool, elapsed: i64) -> bool {
    !terminated || elapsed < TEN_WEEKS
}

fn eligible(
    store: &Store,
    app: &str,
    trigger: u64,
    now: DateTime,
) -> Option<(String, Vec<Candidate>)> {
    let config = &store.applications.get(app)?.resource_lifecycle_config;
    let role = config.service_role.as_ref()?;
    let policy = config.version_lifecycle_config.as_ref()?;
    // The creation that triggered cleanup is excluded even from the count rule.
    let mut previous: Vec<_> = store
        .application_versions
        .values()
        .filter(|v| v.application_name == app && v.sequence < trigger)
        .collect();
    previous.sort_by_key(|v| std::cmp::Reverse(v.sequence));
    let candidates = previous
        .into_iter()
        .enumerate()
        .rev()
        .filter_map(|(rank, v)| {
            let age = now.secs().saturating_sub(v.date_created.secs());
            let delete_bundle = due(policy, age, rank)?;
            if store.environments.values().any(|e| {
                e.application_name == app
                    && e.version_label.as_deref() == Some(v.version_label.as_str())
                    && protected(
                        e.is_terminated(),
                        now.secs().saturating_sub(e.date_updated.secs()),
                    )
            }) {
                return None;
            }
            Some(Candidate {
                label: v.version_label.clone(),
                arn: v.arn.clone(),
                sequence: v.sequence,
                delete_bundle,
            })
        })
        .take(LIMIT)
        .collect();
    Some((role.clone(), candidates))
}

async fn permitted(
    ctx: &OperationContext<'_>,
    region: &str,
    role: &str,
    action: &str,
    resource: &str,
) -> bool {
    matches!(
        iam_role::role_action_decision_through(ctx.callback(), region, role, action, resource, &[])
            .await,
        Some(Decision::Allowed)
    )
}

fn remove(
    store: &mut Store,
    app: &str,
    trigger: u64,
    now: DateTime,
    role: &str,
    item: &Candidate,
) -> Option<S3Location> {
    // Recheck the live version, policy and any intervening deployment after the IAM read.
    let (active, versions) = eligible(store, app, trigger, now)?;
    if role != active || !versions.contains(item) {
        return None;
    }
    let version = store
        .application_versions
        .remove(&(app.to_owned(), item.label.clone()))?;
    store.record_completed_activity(
        &super::new_request_id(),
        "deleteApplicationVersion",
        None,
        super::EventSubject {
            application_name: Some(app.to_owned()),
            version_label: Some(item.label.clone()),
            ..Default::default()
        },
    );
    if !item.delete_bundle {
        return None;
    }
    let bundle = version.source_bundle?;
    if store
        .application_versions
        .values()
        .filter_map(|v| v.source_bundle.as_ref())
        .any(|source| source.s3_bucket == bundle.s3_bucket && source.s3_key == bundle.s3_key)
    {
        return None;
    }
    Some(bundle)
}

/// Never turn a cleanup failure into a failed creation. Hold no state lock across IAM or S3 calls.
pub(crate) async fn apply<Eng: Send + Sync + 'static>(
    engine: &Eng,
    ctx: &OperationContext<'_>,
    region: &str,
    app: &str,
    trigger: u64,
    now: DateTime,
) {
    let Some(state) = super::service_state(engine) else {
        return;
    };
    let Some((role, candidates)) = eligible(&state.lock(), app, trigger, now) else {
        return;
    };
    if candidates.is_empty()
        || !iam_role::role_is_held_through(ctx.callback(), region, &role).await
        || iam_role::role_is_unassumable(ctx, region, &role, PRINCIPAL).await
    {
        return;
    }
    for candidate in candidates {
        if !permitted(
            ctx,
            region,
            &role,
            "elasticbeanstalk:DeleteApplicationVersion",
            &candidate.arn,
        )
        .await
        {
            continue;
        }
        let Some(bundle) = remove(&mut state.lock(), app, trigger, now, &role, &candidate) else {
            continue;
        };
        let (Some(bucket), Some(key)) = (bundle.s3_bucket.as_deref(), bundle.s3_key.as_deref())
        else {
            continue;
        };
        let sample = super::sample_application_source_bundle(region);
        if sample.s3_bucket == bundle.s3_bucket
            || !permitted(
                ctx,
                region,
                &role,
                "s3:DeleteObject",
                &format!("arn:aws:s3:::{bucket}/{key}"),
            )
            .await
        {
            continue;
        }
        if super::source_bundle_deletion_refusal(engine, ctx, region, &bundle)
            .await
            .is_some()
        {
            tracing::warn!("Elastic Beanstalk expired a version but its source was retained");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ops::types::{MaxAgeRule, MaxCountRule};

    #[test]
    fn version_age_is_strict_and_count_excludes_the_trigger() {
        let policy = ApplicationVersionLifecycleConfig {
            max_age_rule: Some(MaxAgeRule {
                enabled: true,
                max_age_in_days: Some(5),
                delete_source_from_s3: Some(true),
            }),
            max_count_rule: Some(MaxCountRule {
                enabled: true,
                max_count: Some(2),
                delete_source_from_s3: Some(false),
            }),
        };
        assert_eq!(due(&policy, 5 * DAY - 1, 0), None);
        assert_eq!(due(&policy, 5 * DAY, 1), None);
        assert_eq!(due(&policy, 5 * DAY + 1, 0), Some(true));
        assert_eq!(due(&policy, 0, 2), Some(false));
        assert_eq!(due(&policy, 6 * DAY, 2), Some(true));
        assert_eq!(due(&Default::default(), 100 * DAY, 200), None);
    }

    #[test]
    fn active_and_recently_terminated_environments_protect_versions() {
        assert!(protected(false, 2 * TEN_WEEKS));
        assert!(protected(true, TEN_WEEKS - 1));
        assert!(!protected(true, TEN_WEEKS));
    }
}
