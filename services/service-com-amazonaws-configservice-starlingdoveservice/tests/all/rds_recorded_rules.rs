// SPDX-License-Identifier: CC0-1.0

//! Rule applicability and decisions on a single recorded configuration.
use serde_json::{json, Value};
use service_com_amazonaws_configservice_starlingdoveservice::state::{
    ManagedRule, RecordedConfiguration, RecordedSubject, RuleParameters, MANAGED_RULES,
};

const ENCRYPTED: &str = "RDS_STORAGE_ENCRYPTED";
const INSTANCE: &str = "RDS_INSTANCE_DELETION_PROTECTION_ENABLED";
const CLUSTER: &str = "RDS_CLUSTER_DELETION_PROTECTION_ENABLED";
const SNAPSHOT: &str = "RDS_SNAPSHOTS_PUBLIC_PROHIBITED";

fn rule(id: &str) -> &'static ManagedRule {
    MANAGED_RULES.iter().find(|r| r.identifier == id).unwrap()
}

fn evaluate(id: &str, data: Value, params: Option<&str>) -> &'static str {
    let recorded = RecordedConfiguration {
        configuration: data,
        supplementary: Default::default(),
    };
    (rule(id).verdict)(&RecordedSubject {
        recorded: &recorded,
        tags: &Default::default(),
        parameters: &RuleParameters::of(params),
    })
}

#[test]
fn rule_type_boundaries_precede_user_scope() {
    for (name, kinds) in [
        (ENCRYPTED, vec![0]),
        (INSTANCE, vec![0]),
        (CLUSTER, vec![1]),
        (SNAPSHOT, vec![2, 3]),
    ] {
        for (index, ty) in [
            "AWS::RDS::DBInstance",
            "AWS::RDS::DBCluster",
            "AWS::RDS::DBSnapshot",
            "AWS::RDS::DBClusterSnapshot",
            "AWS::S3::Bucket",
        ]
        .iter()
        .enumerate()
        {
            assert_eq!(
                rule(name).accepts_resource_type(ty),
                kinds.contains(&index),
                "{name} {ty}"
            );
        }
    }
}

#[test]
fn encryption_checks_optional_key_and_storage_flag() {
    let data = json!({"storageEncrypted":true,"kmsKeyId":"arn:aws:kms:us-east-1:000000000000:key/example-id"});
    assert_eq!(evaluate(ENCRYPTED, data.clone(), None), "COMPLIANT");
    assert_eq!(
        evaluate(
            ENCRYPTED,
            data.clone(),
            Some(r#"{"kmsKeyId":"example-id"}"#)
        ),
        "COMPLIANT"
    );
    assert_eq!(
        evaluate(ENCRYPTED, data.clone(), Some(r#"{"kmsKeyId":"other-id"}"#)),
        "NON_COMPLIANT"
    );
    assert_eq!(
        evaluate(
            ENCRYPTED,
            data,
            Some(r#"{"kmsKeyId":"arn:aws:kms:us-west-2:000000000000:key/example-id"}"#)
        ),
        "NON_COMPLIANT"
    );
    assert_eq!(
        evaluate(ENCRYPTED, json!({"storageEncrypted":false}), None),
        "NON_COMPLIANT"
    );
}

#[test]
fn deletion_and_snapshot_visibility_are_independent() {
    for flag in [true, false] {
        let data = json!({"public":flag,"deletionProtection":flag});
        for id in [INSTANCE, CLUSTER] {
            assert_eq!(
                evaluate(id, data.clone(), None),
                if flag { "COMPLIANT" } else { "NON_COMPLIANT" }
            );
        }
        assert_eq!(
            evaluate(SNAPSHOT, data, None),
            if flag { "NON_COMPLIANT" } else { "COMPLIANT" }
        );
    }
    let member = json!({"engine":"aurora-postgresql","dbInstanceIdentifier":"a","dbClusterIdentifier":"b","deletionProtection":false});
    assert_eq!(evaluate(INSTANCE, member, None), "NOT_APPLICABLE");
    assert_ne!(evaluate(SNAPSHOT, json!({}), None), "COMPLIANT");
}
