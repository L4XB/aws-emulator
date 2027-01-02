// SPDX-License-Identifier: CC0-1.0

//! A controlled clock for local EBS snapshot policies. The caller advances time,
//! never a list of volumes, desired events, snapshot IDs or expected outcomes.
//! EC2 owns all volumes and snapshots. Each mutation goes through its public API.
//! Scope: one stable, tag-targeted custom policy with distinct schedule times per
//! runner. Use one runner throughout the policy's life in an isolated emulator.

use crate::ops::types::{Schedule, Tag};
use crate::state::{ComAmazonawsDlmDlm20180112State, LifecyclePolicyRecord};
use smithy_server_runtime::EmbeddedEmulator;
use std::collections::{BTreeMap, VecDeque};

type Tags = BTreeMap<String, String>;
type Result<T> = std::result::Result<T, &'static str>;

/// No deletion can refer to a snapshot created outside this runner.
#[derive(Debug)]
struct SnapshotClock {
    region: String,
    policy_id: String,
    through: u64,
    history: BTreeMap<(String, String), VecDeque<String>>,
    interrupted: bool,
}

/// Acknowledgements from EC2 for one batch. The caller can independently read
/// the retained snapshots, including the volume IDs and tags.
#[derive(Default, Debug)]
pub struct Tick {
    pub initiated: Vec<(u64, String, String)>,
    pub retired: Vec<String>,
    pub role_rejected: bool,
}

impl SnapshotClock {
    /// Start after the given UTC epoch second, with no imported retention history.
    pub fn new(region: String, policy_id: String, through: u64) -> Self {
        Self {
            region,
            policy_id,
            through,
            history: BTreeMap::new(),
            interrupted: false,
        }
    }

    /// Drive a stable policy over (previous, through]. Refuse to retry a partial
    /// mutation batch, including a transport failure after a possible EC2 write.
    pub async fn advance(
        &mut self,
        engine: &::engine::InMemoryEngine,
        local: &EmbeddedEmulator,
        through: u64,
    ) -> Result<Tick> {
        if self.interrupted
            || through < self.through
            || through - self.through > 31 * 86400
            || through > 253402300799
        {
            return Err("invalid or interrupted DLM interval");
        }
        let state = engine.state::<ComAmazonawsDlmDlm20180112State>();
        let policy = state
            .lock()
            .policy(&self.region, &self.policy_id)
            .cloned()
            .ok_or("no such policy")?;
        self.interrupted = true;
        let result = self.run(local, policy, through).await?;
        self.through = through;
        self.interrupted = false;
        Ok(result)
    }

    async fn run(
        &mut self,
        local: &EmbeddedEmulator,
        policy: LifecyclePolicyRecord,
        through: u64,
    ) -> Result<Tick> {
        let mut tick = Tick::default();
        let changed = policy
            .date_modified
            .max(policy.date_created)
            .duration_since(std::time::UNIX_EPOCH)
            .map_err(|_| "invalid policy date")?;
        if changed > std::time::Duration::from_secs(self.through) {
            return Err("cannot apply a new policy to a past interval");
        }
        if policy.state == "DISABLED" {
            return Ok(tick);
        }
        let details = policy.policy_details.as_ref().ok_or("no details")?;
        if policy.default_policy
            || policy.state != "ENABLED"
            || details.policy_type.as_deref() != Some("EBS_SNAPSHOT_MANAGEMENT")
            || !matches!(details.resource_types.as_deref(), Some([kind]) if kind == "VOLUME")
            || !matches!(details.resource_locations.as_deref(), None | Some([]))
                && !matches!(details.resource_locations.as_deref(), Some([place]) if place == "CLOUD")
        {
            return Err("unsupported snapshot policy");
        }
        let selector = details
            .target_tags
            .as_deref()
            .filter(|x| !x.is_empty())
            .ok_or("no target tags")?;
        let events = timeline(
            details.schedules.as_deref().unwrap_or_default(),
            self.through,
            through,
        )?;
        if events.is_empty() {
            return Ok(tick);
        }
        if !linked_role(local, &policy.execution_role_arn).await? {
            tick.role_rejected = true;
            return Ok(tick);
        }
        let volumes = volumes(local, &self.region).await?;
        for (at, group, schedule, count) in events {
            for (id, tags) in &volumes {
                if !matches_target(selector, tags) {
                    continue;
                }
                let mut copied = Tags::new();
                if schedule.copy_tags == Some(true) {
                    copied.extend(
                        tags.iter()
                            .filter(|(k, _)| !k.starts_with("aws:"))
                            .map(|(k, v)| (k.clone(), v.clone())),
                    );
                }
                for tag in schedule.tags_to_add.iter().flatten() {
                    copied.insert(tag.key.clone(), tag.value.clone());
                }
                let mut args = vec![
                    ("VolumeId".into(), id.clone()),
                    (
                        "Description".into(),
                        format!("DLM {} {} {}", self.policy_id, group, at),
                    ),
                ];
                if !copied.is_empty() {
                    args.push(("TagSpecification.1.ResourceType".into(), "snapshot".into()));
                    for (n, (k, v)) in copied.into_iter().enumerate() {
                        args.push((format!("TagSpecification.1.Tag.{}.Key", n + 1), k));
                        args.push((format!("TagSpecification.1.Tag.{}.Value", n + 1), v));
                    }
                }
                let xml = query(local, "ec2", &self.region, "CreateSnapshot", args).await?;
                let doc = document(&xml)?;
                let sid = text(doc.root_element(), "snapshotId")?.to_owned();
                if text(doc.root_element(), "volumeId")? != id {
                    return Err("unexpected creation source");
                }
                let tags = vec![
                    ("ResourceId.1".into(), sid.clone()),
                    ("Tag.1.Key".into(), "aws:dlm:lifecycle-policy-id".into()),
                    ("Tag.1.Value".into(), self.policy_id.clone()),
                    ("Tag.2.Key".into(), "aws:dlm:lifecycle-schedule-name".into()),
                    ("Tag.2.Value".into(), group.clone()),
                ];
                let xml = query(local, "ec2", &self.region, "CreateTags", tags).await?;
                if text(document(&xml)?.root_element(), "return")? != "true" {
                    return Err("provenance not confirmed");
                }
                tick.initiated.push((at, id.clone(), sid.clone()));
                let history = self.history.entry((group.clone(), id.clone())).or_default();
                history.push_back(sid);
                while history.len() > count {
                    let old = history.front().unwrap().clone();
                    let xml = query(
                        local,
                        "ec2",
                        &self.region,
                        "DeleteSnapshot",
                        vec![("SnapshotId".into(), old.clone())],
                    )
                    .await?;
                    if text(document(&xml)?.root_element(), "return")? != "true" {
                        return Err("retention not confirmed");
                    }
                    tick.retired.push(old);
                    history.pop_front();
                }
            }
        }
        Ok(tick)
    }
}

type Event<'a> = (u64, &'a String, &'a Schedule, usize);

fn timeline(schedules: &[Schedule], from: u64, to: u64) -> Result<Vec<Event<'_>>> {
    if !(1..=4).contains(&schedules.len()) {
        return Err("unsupported schedule count");
    }
    let mut names = std::collections::BTreeSet::new();
    let mut events = Vec::new();
    for schedule in schedules {
        let group = schedule
            .name
            .as_ref()
            .filter(|n| !n.is_empty())
            .ok_or("no schedule name")?;
        if !names.insert(group) {
            return Err("duplicate schedule name");
        }
        let (due, count) = occurrences(schedule, from, to)?;
        events.extend(due.into_iter().map(|at| (at, group, schedule, count)));
    }
    events.sort_by_key(|e| e.0);
    // AWS can coalesce simultaneous schedules. This local profile does not model coalescing.
    if events.windows(2).any(|p| p[0].0 == p[1].0) {
        return Err("overlapping snapshot schedules");
    }
    Ok(events)
}

fn matches_target(selector: &[Tag], volume: &Tags) -> bool {
    selector
        .iter()
        .any(|tag| volume.get(&tag.key) == Some(&tag.value))
}

fn occurrences(schedule: &Schedule, from: u64, to: u64) -> Result<(Vec<u64>, usize)> {
    let create = schedule
        .create_rule
        .as_ref()
        .ok_or("missing creation rule")?;
    let retain = schedule
        .retain_rule
        .as_ref()
        .ok_or("missing retention rule")?;
    if create.interval_unit.as_deref() != Some("HOURS")
        || create.cron_expression.is_some()
        || create.location.as_deref().unwrap_or("CLOUD") != "CLOUD"
        || create.scripts.as_ref().is_some_and(|x| !x.is_empty())
        || schedule
            .cross_region_copy_rules
            .as_ref()
            .is_some_and(|x| !x.is_empty())
        || schedule.share_rules.as_ref().is_some_and(|x| !x.is_empty())
        || schedule
            .variable_tags
            .as_ref()
            .is_some_and(|x| !x.is_empty())
        || schedule.archive_rule.is_some()
        || schedule.fast_restore_rule.is_some()
        || retain.interval.unwrap_or(0) != 0
    {
        return Err("unsupported schedule");
    }
    let Some([clock]) = create.times.as_deref() else {
        return Err("expected one UTC start time");
    };
    let (h, m) = clock.split_once(':').ok_or("invalid time")?;
    let h: u64 = h.parse().map_err(|_| "invalid hour")?;
    let m: u64 = m.parse().map_err(|_| "invalid minute")?;
    let hours = create.interval.unwrap_or_default();
    let count = retain.count.unwrap_or_default();
    if h >= 24
        || m >= 60
        || !(1..=24).contains(&hours)
        || 24 % hours != 0
        || !(1..=1000).contains(&count)
    {
        return Err("invalid cadence or retention");
    }
    let period = hours as u64 * 3600;
    let offset = (h * 3600 + m * 60) % period;
    let first = from + period - (from + period - offset) % period;
    Ok((
        (first..=to).step_by(period as usize).collect(),
        count as usize,
    ))
}

async fn query(
    local: &EmbeddedEmulator,
    service: &str,
    region: &str,
    action: &str,
    args: Vec<(String, String)>,
) -> Result<String> {
    let (host, version) = match service {
        "iam" => ("iam.amazonaws.com".to_owned(), "2010-05-08"),
        "ec2" => (format!("ec2.{region}.amazonaws.com"), "2016-11-15"),
        _ => return Err("unsupported local query service"),
    };
    let body = form_urlencoded::Serializer::new(String::new())
        .append_pair("Action", action)
        .append_pair("Version", version)
        .extend_pairs(args)
        .finish();
    let mut request = http::Request::post(format!("https://{host}/"))
        .header("host", &host)
        .header(
            "content-type",
            "application/x-www-form-urlencoded; charset=utf-8",
        )
        .body(body.into_bytes())
        .map_err(|_| "invalid callback")?;
    service_common::in_process_sigv4::sign_callback_request(&mut request, service, region, local)
        .await
        .map_err(|_| "callback signing failed")?;
    let request = aws_smithy_runtime_api::http::Request::try_from(
        request.map(aws_smithy_types::body::SdkBody::from),
    )
    .map_err(|_| "cannot encode callback")?;
    let reply =
        aws_smithy_runtime_api::client::http::HttpConnector::call(&local.http_connector(), request)
            .await
            .map_err(|_| "local service unavailable")?;
    if !(200..300).contains(&reply.status().as_u16()) {
        return Err(match action {
            "CreateSnapshot" => "snapshot creation failed",
            "DeleteSnapshot" => "snapshot retirement failed",
            "CreateTags" => "provenance failed",
            "DescribeVolumes" => "volume inventory failed",
            "GetRole" => "role lookup failed",
            _ => "attachment lookup failed",
        });
    }
    let bytes = reply
        .body()
        .bytes()
        .filter(|b| b.len() <= 8 * 1024 * 1024)
        .ok_or("callback payload missing or too large")?;
    String::from_utf8(bytes.to_vec()).map_err(|_| "callback encoding")
}

fn document(xml: &str) -> Result<roxmltree::Document<'_>> {
    roxmltree::Document::parse(xml).map_err(|_| "malformed callback XML")
}

fn text<'a>(node: roxmltree::Node<'a, '_>, name: &str) -> Result<&'a str> {
    node.children()
        .find(|n| n.tag_name().name() == name)
        .and_then(|n| n.text())
        .filter(|s| !s.is_empty())
        .ok_or("missing response field")
}

fn complete(doc: &roxmltree::Document<'_>) -> Result<()> {
    if doc.descendants().any(|n| match n.tag_name().name() {
        "nextToken" => n.text().is_some_and(|s| !s.is_empty()),
        "IsTruncated" => n.text() != Some("false"),
        _ => false,
    }) {
        return Err("partial inventory");
    }
    Ok(())
}

async fn volumes(local: &EmbeddedEmulator, region: &str) -> Result<BTreeMap<String, Tags>> {
    let response = query(local, "ec2", region, "DescribeVolumes", vec![]).await?;
    let doc = document(&response)?;
    complete(&doc)?;
    let mut out = BTreeMap::new();
    let items = doc
        .descendants()
        .find(|n| n.tag_name().name() == "volumeSet")
        .ok_or("missing inventory")?;
    for item in items.children().filter(|n| n.tag_name().name() == "item") {
        if !matches!(text(item, "status")?, "available" | "in-use") {
            continue;
        }
        let id = text(item, "volumeId")?.to_owned();
        let mut tags = Tags::new();
        for tag in item
            .children()
            .filter(|n| n.tag_name().name() == "tagSet")
            .flat_map(|n| n.children())
            .filter(|n| n.tag_name().name() == "item")
        {
            let name = text(tag, "key")?.to_owned();
            let value = tag
                .children()
                .find(|n| n.tag_name().name() == "value")
                .ok_or("missing tag value")?
                .text()
                .unwrap_or("");
            if tags.insert(name, value.to_owned()).is_some() {
                return Err("duplicate volume tag");
            }
        }
        if out.insert(id, tags).is_some() {
            return Err("duplicate volume");
        }
    }
    Ok(out)
}

// This is an explicit fixture contract for the standard service role. It does
// not implement general IAM policy evaluation or impersonate the execution role.
// Only unconditional service statements in the fixture profile are supported.
// This is not a general IAM simulator.
fn service_granted(document: &serde_json::Value) -> Result<bool> {
    use serde_json::Value;
    fn many(v: &Value) -> &[Value] {
        match v {
            Value::Array(a) => a,
            _ => std::slice::from_ref(v),
        }
    }
    let mut grant = false;
    for statement in many(&document["Statement"]) {
        let principals = &statement["Principal"];
        if statement
            .as_object()
            .ok_or("invalid statement")?
            .keys()
            .any(|k| !matches!(k.as_str(), "Sid" | "Effect" | "Principal" | "Action"))
            || !principals
                .as_object()
                .is_some_and(|p| p.len() == 1 && p.contains_key("Service"))
            || many(&statement["Action"]).is_empty()
            || !many(&statement["Action"]).iter().all(|v| {
                v.as_str()
                    .is_some_and(|s| s.eq_ignore_ascii_case("sts:AssumeRole"))
            })
        {
            return Err("unsupported execution role profile");
        }
        let services = many(&principals["Service"]);
        if services.is_empty()
            || services.iter().any(|s| {
                !s.as_str()
                    .is_some_and(|v| v.ends_with(".amazonaws.com") && !v.contains(['*', '?']))
            })
        {
            return Err("unsupported service name");
        }
        let applies = services.iter().any(|s| s == "dlm.amazonaws.com");
        match statement["Effect"].as_str() {
            Some("Deny") if applies => return Ok(false),
            Some("Allow") if applies => grant = true,
            Some("Allow" | "Deny") => (),
            _ => return Err("bad effect"),
        }
    }
    Ok(grant)
}

async fn linked_role(local: &EmbeddedEmulator, arn: &str) -> Result<bool> {
    let role = arn.rsplit('/').next().ok_or("invalid role ARN")?;
    let args = vec![("RoleName".to_owned(), role.to_owned())];
    let response = query(local, "iam", "us-east-1", "GetRole", args.clone()).await?;
    let doc = document(&response)?;
    let entity = doc
        .descendants()
        .find(|n| n.tag_name().name() == "Role")
        .ok_or("missing role")?;
    if text(entity, "Arn")? != arn {
        return Ok(false);
    }
    let raw = text(entity, "AssumeRolePolicyDocument")?;
    let policy = if raw.trim_start().starts_with('{') {
        raw.to_owned()
    } else {
        percent_encoding::percent_decode_str(raw)
            .decode_utf8()
            .map_err(|_| "invalid role encoding")?
            .into_owned()
    };
    let actual: serde_json::Value =
        serde_json::from_str(&policy).map_err(|_| "bad trust document")?;
    if !service_granted(&actual)? {
        return Ok(false);
    }
    let response = query(local, "iam", "us-east-1", "ListAttachedRolePolicies", args).await?;
    let doc = document(&response)?;
    complete(&doc)?;
    let present = doc.descendants().any(|n| {
        n.tag_name().name() == "PolicyArn"
            && n.text()
                == Some("arn:aws:iam::aws:policy/service-role/AWSDataLifecycleManagerServiceRole")
    });
    Ok(present)
}

/// Optional process-local clock. A controller queues a single deadline. The
/// next matching policy read reconciles it using the service's own callbacks.
/// A client cannot supply a deadline or a callback over HTTP.
#[derive(Debug)]
pub struct ControlledPolicy {
    clock: Option<SnapshotClock>,
    due: Option<u64>,
    receipt: Option<Tick>,
}

/// In-memory clocks are isolated per emulator, region and policy.
#[derive(Default)]
pub struct SnapshotTimers {
    snapshot_clocks: BTreeMap<(String, String), ControlledPolicy>,
}
impl SnapshotTimers {
    /// Queue a UTC deadline. The first call sets the observation origin.
    pub fn schedule_tick(&mut self, region: &str, policy: &str, epoch: u64) -> Result<()> {
        if self.snapshot_clocks.len() >= 1024
            && !self
                .snapshot_clocks
                .contains_key(&(region.into(), policy.into()))
        {
            return Err("timer capacity");
        }
        let runner = self
            .snapshot_clocks
            .entry((region.into(), policy.into()))
            .or_insert_with(|| ControlledPolicy {
                clock: Some(SnapshotClock::new(
                    region.to_string(),
                    policy.to_string(),
                    epoch,
                )),
                due: None,
                receipt: None,
            });
        if runner.clock.is_none() || runner.receipt.is_some() || runner.due.is_some() {
            return Err("previous tick unresolved");
        }
        runner.due = Some(epoch);
        Ok(())
    }

    /// Take one completed batch, preserving the retention history.
    pub fn take_tick(&mut self, region: &str, policy: &str) -> Result<Tick> {
        self.snapshot_clocks
            .get_mut(&(region.into(), policy.into()))
            .and_then(|r| r.receipt.take())
            .ok_or("no tick")
    }
}

pub(crate) async fn reconcile<Eng: Send + Sync + 'static>(
    engine: &Eng,
    local: &EmbeddedEmulator,
    region: &str,
    policy: &str,
) -> Result<()> {
    let Some(engine) = (engine as &dyn std::any::Any).downcast_ref::<engine::InMemoryEngine>()
    else {
        return Ok(());
    };
    let handle = engine.state::<SnapshotTimers>();
    let key = (region.to_owned(), policy.to_owned());
    let (due, mut clock) = {
        let mut state = handle.lock();
        let Some(slot) = state.snapshot_clocks.get_mut(&key) else {
            return Ok(());
        };
        if slot.clock.is_none() {
            return Err("tick in progress or interrupted");
        }
        let Some(due) = slot.due.take() else {
            return Ok(());
        };
        (due, slot.clock.take().ok_or("tick already running")?)
    };
    let receipt = clock.advance(engine, local, due).await?;
    let mut state = handle.lock();
    let slot = state
        .snapshot_clocks
        .get_mut(&key)
        .ok_or("policy removed")?;
    slot.clock = Some(clock);
    slot.receipt = Some(receipt);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ops::types::{CreateRule, RetainRule};

    fn every(hours: i32, at: &str) -> Schedule {
        Schedule {
            create_rule: Some(CreateRule {
                times: Some(vec![at.into()]),
                interval: Some(hours),
                interval_unit: Some("HOURS".into()),
                ..Default::default()
            }),
            retain_rule: Some(RetainRule {
                count: Some(4),
                ..Default::default()
            }),
            ..Default::default()
        }
    }

    #[test]
    fn schedules_keep_separate_histories_and_preflight_conflicts() {
        let make = |name: &str, at: &str| Schedule {
            name: Some(name.to_owned()),
            ..every(24, at)
        };
        let items = [make("late", "17:00"), make("early", "03:00")];
        let due = timeline(&items, 0, 2 * 86400).unwrap();
        assert_eq!(
            due.iter().map(|event| event.1.as_str()).collect::<Vec<_>>(),
            ["early", "late", "early", "late"]
        );
        assert!(timeline(&[make("a", "04:00"), make("b", "04:00")], 0, 86400).is_err());
        assert!(timeline(&[make("a", "04:00"), make("a", "02:00")], 0, 86400).is_err());
    }

    #[test]
    fn unrelated_denial_does_not_cancel_service_grant() {
        let service = |effect: &str, principal: &str| serde_json::json!({"Effect":effect,"Principal":{"Service":[principal]},"Action":["sts:AssumeRole"]});
        let grant = service("Allow", "dlm.amazonaws.com");
        let deny = service("Deny", "dlm.amazonaws.com");
        let other = service("Deny", "ec2.amazonaws.com");
        assert!(service_granted(&serde_json::json!({"Statement":[grant,other]})).unwrap());
        assert!(!service_granted(&serde_json::json!({"Statement":[deny,grant]})).unwrap());
        assert!(!service_granted(&serde_json::json!({"Statement":[grant,deny]})).unwrap());
        let mut conditional = grant;
        conditional["Condition"] = serde_json::json!({});
        assert!(service_granted(&serde_json::json!({"Statement":conditional})).is_err());
    }

    #[test]
    fn boundaries_partition_the_whole_interval() {
        for hours in [1, 2, 3, 4, 6, 8, 12, 24] {
            let rule = every(hours, "17:25");
            let (whole, count) = occurrences(&rule, 0, 86400 * 3).unwrap();
            assert_eq!(count, 4);
            assert_eq!(whole.len(), (72 / hours) as usize);
            let pivot = 17 * 3600 + 25 * 60;
            let (mut first, _) = occurrences(&rule, 0, pivot).unwrap();
            assert_eq!(first.last(), Some(&pivot));
            assert!(occurrences(&rule, pivot, pivot).unwrap().0.is_empty());
            first.extend(occurrences(&rule, pivot, 86400 * 3).unwrap().0);
            assert_eq!(first, whole);
        }
    }

    #[test]
    fn no_implicit_fallback_to_daily_or_local_only() {
        for rule in [
            every(0, "03:00"),
            every(5, "08:00"),
            every(12, "25:00"),
            every(24, "13:71"),
        ] {
            assert!(occurrences(&rule, 0, 86400).is_err());
        }
        let mut rule = every(24, "00:00");
        assert_eq!(occurrences(&rule, 0, 86400).unwrap().0, vec![86400]);
        rule.cross_region_copy_rules = Some(vec![Default::default()]);
        assert!(occurrences(&rule, 0, 86400).is_err());
    }

    #[test]
    fn outstanding_deadlines_cannot_be_overwritten_or_read_early() {
        let mut timers = SnapshotTimers::default();
        timers.schedule_tick("us-east-1", "one", 0).unwrap();
        assert!(timers.schedule_tick("us-east-1", "one", 1).is_err());
        assert!(timers.take_tick("us-east-1", "one").is_err());
        timers.schedule_tick("us-west-2", "one", 0).unwrap();
        timers.schedule_tick("us-east-1", "two", 0).unwrap();
    }

    #[test]
    fn incomplete_inventories_do_not_authorize_mutations() {
        for body in [
            "<r><nextToken>more</nextToken></r>",
            "<r><IsTruncated>true</IsTruncated></r>",
        ] {
            assert!(complete(&document(body).unwrap()).is_err());
        }
        assert!(complete(&document("<r><IsTruncated>false</IsTruncated></r>").unwrap()).is_ok());
    }

    #[test]
    fn matching_requires_a_complete_key_value_pair() {
        let volume = Tags::from([
            ("Department".into(), "returns".into()),
            ("Site".into(), "west".into()),
        ]);
        let tag = |key: &str, value: &str| Tag {
            key: key.into(),
            value: value.into(),
        };
        assert!(!matches_target(&[tag("Site", "returns")], &volume));
        assert!(matches_target(
            &[tag("Department", "field"), tag("Site", "west")],
            &volume
        ));
    }
}
