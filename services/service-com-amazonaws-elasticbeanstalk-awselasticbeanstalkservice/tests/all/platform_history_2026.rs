// SPDX-License-Identifier: CC0-1.0

use service_com_amazonaws_elasticbeanstalk_awselasticbeanstalkservice::state::{
    managed_platform_version, solution_stack_named, unpublished_solution_stack_refusal,
};

#[test]
fn al2023_platforms_resolve_by_exact_name_and_managed_arn() {
    let mut names: Vec<_> = (11..=15)
        .map(|minor| format!("64bit Amazon Linux 2023 v4.14.3 running Python 3.{minor}"))
        .collect();
    names.push("64bit Amazon Linux 2023 v4.11.3 running Go 1".to_string());
    for name in names {
        let stack = solution_stack_named(&name).expect("published AL2023 stack");
        assert!(unpublished_solution_stack_refusal(Some(&name)).is_none());
        let arn = stack.platform_arn("us-east-1");
        let version = managed_platform_version("us-east-1", &arn).expect("managed version");
        assert!(version.is_recommended());
        assert_eq!(version.platform_arn("us-east-1"), arn);
    }
}

#[test]
fn al2023_does_not_alias_other_releases_or_interchange_families() {
    for name in [
        "64bit Amazon Linux 2023 v4.7.0 running Python 3.12",
        "64bit Amazon Linux 2023 v3.5.0 running Go 1",
        "64bit Amazon Linux 2023 v4.14.3 running Go 1",
        "64bit Amazon Linux 2023 v4.11.3 running Python 3.12",
        "64bit Amazon Linux 2023 v99.99.99 running Python 3.12",
    ] {
        assert!(solution_stack_named(name).is_none());
        assert!(unpublished_solution_stack_refusal(Some(name)).is_some());
    }
}
