// SPDX-License-Identifier: CC0-1.0

//! What [`deployment_target_count`] resolves, over a store built in place.
//!
//! These tables span the selector forms exhaustively and cheaply — every
//! `TagFilterType`, a filter naming only one member, an empty tag set, a
//! deregistered instance — where building the same row over the wire costs a
//! registration, a tagging call and a deployment each. The rule they pin is
//! also asserted end-to-end, through the operations a client calls, in
//! `tests/all/codedeploy_deployment_outcome.rs`.

use super::*;

/// A deployment group of `platform` carrying no selector at all; each case
/// below sets the one member it is about.
fn group(platform: &str) -> DeploymentGroup {
    DeploymentGroup {
        deployment_group_id: "dgid".to_string(),
        deployment_group_name: "dg".to_string(),
        application_name: "app".to_string(),
        service_role_arn: "arn:aws:iam::123456789012:role/CodeDeployRole".to_string(),
        deployment_config_name: "CodeDeployDefault.OneAtATime".to_string(),
        compute_platform: platform.to_string(),
        ec2_tag_filters: Vec::new(),
        on_premises_instance_tag_filters: Vec::new(),
        auto_scaling_groups: Vec::new(),
        auto_scaling_launch_hooks: BTreeMap::new(),
        trigger_configurations: Vec::new(),
        alarm_configuration: None,
        auto_rollback_configuration: None,
        outdated_instances_strategy: None,
        deployment_style: None,
        blue_green_deployment_configuration: None,
        load_balancer_info: None,
        ec2_tag_set: None,
        on_premises_tag_set: None,
        ecs_services: Vec::new(),
        ec2_deployment_options: None,
        deployment_queue: None,
        termination_hook_enabled: false,
        tags: Vec::new(),
        create_time_ms: 0,
        region: "us-east-1".to_string(),
    }
}

fn tag(key: &str, value: &str) -> Tag {
    Tag {
        key: Some(key.to_string()),
        value: Some(value.to_string()),
    }
}

/// One on-premises tag filter: `kind` is a `TagFilterType` value, or `None`
/// for a filter that states no type.
fn filter(key: Option<&str>, value: Option<&str>, kind: Option<&str>) -> TagFilter {
    TagFilter {
        key: key.map(str::to_string),
        value: value.map(str::to_string),
        r#type: kind.map(str::to_string),
    }
}

/// Put one on-premises instance in the registry.
fn register(
    state: &mut ComAmazonawsCodedeployCodedeploy20141006State,
    name: &str,
    tags: Vec<Tag>,
) {
    let registration_id = mint_uuid_from(&mut state.next_id, "on-premises-registration");
    state.register_on_premises_instance(OnPremisesInstance {
        instance_name: name.to_string(),
        instance_arn: instance_arn("us-east-1", name, &registration_id),
        iam_user_arn: Some(format!("arn:aws:iam::123456789012:user/{name}")),
        iam_session_arn: None,
        register_time_ms: 1,
        tags,
    });
}

/// RULE: an EC2/on-premises deployment group targets the REGISTERED
/// on-premises instances its `onPremisesInstanceTagFilters` (any filter) or
/// its `onPremisesTagSet` (one filter from every group) select.
#[test]
fn a_server_group_targets_the_on_premises_instances_it_selects() {
    // Rows differ along the selector the group carries, the `TagFilterType`
    // it uses, and whether the instance's tags satisfy it.
    struct Case {
        case: &'static str,
        filters: Vec<TagFilter>,
        tag_set: Option<Vec<Vec<TagFilter>>>,
        expected: usize,
    }
    let cases = vec![
        Case {
            case: "no selector at all",
            filters: Vec::new(),
            tag_set: None,
            expected: 0,
        },
        Case {
            case: "KEY_AND_VALUE matching both instances",
            filters: vec![filter(Some("Env"), Some("prod"), Some("KEY_AND_VALUE"))],
            tag_set: None,
            expected: 2,
        },
        Case {
            case: "KEY_AND_VALUE matching neither",
            filters: vec![filter(Some("Env"), Some("staging"), Some("KEY_AND_VALUE"))],
            tag_set: None,
            expected: 0,
        },
        Case {
            case: "KEY_AND_VALUE naming only the key",
            filters: vec![filter(Some("Env"), None, Some("KEY_AND_VALUE"))],
            tag_set: None,
            expected: 0,
        },
        Case {
            case: "KEY_AND_VALUE naming only the value",
            filters: vec![filter(None, Some("prod"), Some("KEY_AND_VALUE"))],
            tag_set: None,
            expected: 0,
        },
        Case {
            case: "KEY_ONLY, which ignores the value",
            filters: vec![filter(Some("Rack"), Some("ignored"), Some("KEY_ONLY"))],
            tag_set: None,
            expected: 1,
        },
        Case {
            case: "VALUE_ONLY, which ignores the key",
            filters: vec![filter(Some("ignored"), Some("seven"), Some("VALUE_ONLY"))],
            tag_set: None,
            expected: 1,
        },
        Case {
            case: "no type, so the members the filter names",
            filters: vec![filter(Some("Env"), Some("prod"), None)],
            tag_set: None,
            expected: 2,
        },
        Case {
            case: "a filter naming nothing",
            filters: vec![filter(None, None, None)],
            tag_set: None,
            expected: 0,
        },
        Case {
            case: "two filters, either of which includes an instance",
            filters: vec![
                filter(Some("Rack"), Some("seven"), Some("KEY_AND_VALUE")),
                filter(Some("Env"), Some("prod"), Some("KEY_AND_VALUE")),
            ],
            tag_set: None,
            expected: 2,
        },
        Case {
            case: "a tag set whose every group matches one instance",
            filters: Vec::new(),
            tag_set: Some(vec![
                vec![filter(Some("Env"), Some("prod"), Some("KEY_AND_VALUE"))],
                vec![filter(Some("Rack"), Some("seven"), Some("KEY_AND_VALUE"))],
            ]),
            expected: 1,
        },
        Case {
            case: "a tag set with a group nothing matches",
            filters: Vec::new(),
            tag_set: Some(vec![
                vec![filter(Some("Env"), Some("prod"), Some("KEY_AND_VALUE"))],
                vec![filter(Some("Rack"), Some("nine"), Some("KEY_AND_VALUE"))],
            ]),
            expected: 0,
        },
        Case {
            case: "an empty tag set",
            filters: Vec::new(),
            tag_set: Some(Vec::new()),
            expected: 0,
        },
    ];

    for case in cases {
        let mut state = ComAmazonawsCodedeployCodedeploy20141006State::default();
        register(
            &mut state,
            "rack-seven",
            vec![tag("Env", "prod"), tag("Rack", "seven")],
        );
        register(&mut state, "plain", vec![tag("Env", "prod")]);
        // Tagged exactly like the first and then DEREGISTERED, which deletes
        // its record: there is nothing left for a deployment to target.
        register(
            &mut state,
            "retired",
            vec![tag("Env", "prod"), tag("Rack", "seven")],
        );
        state.deregister_on_premises_instance("retired");

        let mut group = group("Server");
        group.on_premises_instance_tag_filters = case.filters;
        group.on_premises_tag_set = case.tag_set.map(|list| OnPremisesTagSet {
            on_premises_tag_set_list: Some(list),
        });
        let got = deployment_target_count(&state, &group);
        assert_eq!(
            got, case.expected,
            "case {:?}: expected {} target(s), got {got}",
            case.case, case.expected
        );
    }
}

/// RULE: an EC2 selector resolves nothing here — CodeDeploy's state keeps no
/// EC2 inventory — while an ECS group's targets are its `ecsServices` and a
/// Lambda group has exactly one target.
#[test]
fn the_other_selectors_and_platforms_resolve_their_own_targets() {
    let mut state = ComAmazonawsCodedeployCodedeploy20141006State::default();
    register(&mut state, "rack-seven", vec![tag("Env", "prod")]);

    let ec2_filter = EC2TagFilter {
        key: Some("Env".to_string()),
        value: Some("prod".to_string()),
        r#type: Some("KEY_AND_VALUE".to_string()),
    };
    let mut by_ec2_filter = group("Server");
    by_ec2_filter.ec2_tag_filters = vec![ec2_filter.clone()];
    let mut by_ec2_tag_set = group("Server");
    by_ec2_tag_set.ec2_tag_set = Some(EC2TagSet {
        ec2_tag_set_list: Some(vec![vec![ec2_filter]]),
    });
    let mut by_auto_scaling = group("Server");
    by_auto_scaling.auto_scaling_groups = vec!["asg-web".to_string()];
    let mut one_service = group("ECS");
    one_service.ecs_services = vec![ECSService {
        cluster_name: Some("cluster".to_string()),
        service_name: Some("web".to_string()),
    }];
    let mut two_services = group("ECS");
    two_services.ecs_services = vec![
        ECSService {
            cluster_name: Some("cluster".to_string()),
            service_name: Some("web".to_string()),
        },
        ECSService {
            cluster_name: Some("cluster".to_string()),
            service_name: Some("api".to_string()),
        },
    ];

    let cases: &[(&str, DeploymentGroup, usize)] = &[
        ("an ec2 tag filter", by_ec2_filter, 0),
        ("an ec2 tag set", by_ec2_tag_set, 0),
        ("an auto scaling group", by_auto_scaling, 0),
        ("an ecs group with no service", group("ECS"), 0),
        ("an ecs group with one service", one_service, 1),
        ("an ecs group with two services", two_services, 2),
        ("a lambda group", group("Lambda"), 1),
    ];

    for (case, group, expected) in cases {
        let got = deployment_target_count(&state, group);
        assert_eq!(
            got, *expected,
            "case {case:?}: expected {expected} target(s), got {got}"
        );
        assert_eq!(
            terminal_status(got),
            if *expected == 0 {
                DEPLOYMENT_STATUS_FAILED
            } else {
                DEPLOYMENT_STATUS_SUCCEEDED
            },
            "case {case:?}: expected the terminal status its targets imply, got {got} target(s)"
        );
    }
}
