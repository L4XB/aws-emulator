// SPDX-License-Identifier: CC0-1.0

//! The Amazon EC2 half of the SDK seam a RUNNING handler calls another service through — and
//! of the one an Automation runbook's `aws:executeAwsApi` step calls one through, which is the
//! same seam.
//!
//! NOTHING HERE BINDS A REQUEST, and that is the point. Amazon EC2's own model declares
//! `ec2Query` (`smithy_query(query="service_info")`), so a request to it is a form-encoded
//! `Action` with the input laid out in the fields beside it and the answer is an XML document —
//! a binding stated once, for every operation the model declares, by [`super::query_wire`]
//! ([`super::query_wire::Dialect::Ec2Query`]), and dispatched, signed and read back by
//! [`super::aws_api`] exactly as a call to an AWS JSON service is. So what a handler may call
//! on this service is whatever that service models, and no list of operations is written
//! anywhere: a model of 862 operations is reached by one code path, and an operation the model
//! does not declare is the only one a caller is told is not an operation of it
//! (`aws_api::addressed`).
//!
//! What this module holds is that claim CHECKED against the service's own embedded model: the
//! cases below lay one request out per class of value Amazon EC2 carries — ids, filters, paging
//! members, a boolean, nested lists of structures — and assert the fields the `ec2Query`
//! protocol puts them in, read off the very model copy a call is bound from. A model whose
//! member names or `@ec2QueryName` entries moved fails here rather than silently changing what
//! a call sends.

#[cfg(test)]
mod tests {
    use ::serde_json::{json, Value};

    use super::super::query_wire::{bound, Dialect};

    /// The token Amazon EC2's entry in the reachable-services table answers to
    /// (`super::super::aws_api::APIS`), which is the name a client of it is built with.
    const TOKEN: &str = "ec2";

    /// The version a request on this wire names, which is the one the service's own model shape
    /// declares (`smithy_query(query="service_info")` reports `version: 2016-11-15`).
    const VERSION: &str = "2016-11-15";

    /// The fields one bound request carries, as the `name=value` pairs of its form body.
    fn fields(operation: &str, input: &Value) -> Vec<String> {
        let body = bound(TOKEN, operation, input, Dialect::Ec2Query)
            .unwrap_or_else(|why| panic!("case {operation}: the request must lay out, got {why}"));
        String::from_utf8_lossy(&body)
            .split('&')
            .map(ToString::to_string)
            .collect()
    }

    /// Every field the `ec2Query` protocol lays one operation's input out in, for one request
    /// per class of value Amazon EC2's own operations carry.
    ///
    /// Each expected field is the model's: a member travels under its `@ec2QueryName` where it
    /// carries one (`UserIdGroupPairs` -> `Groups`, `DryRun`), else under its `@xmlName`
    /// (`VpcIds` -> `VpcId`, `Resources` -> `ResourceId`) or its own name, capitalised, and
    /// every list travels flattened as `Name.N`
    /// (`smithy_query(query="operation", operation="DescribeVpcs,DescribeInstances,CreateTags,
    /// AuthorizeSecurityGroupIngress")`).
    #[test]
    fn a_request_to_this_service_is_laid_out_as_its_model_declares() {
        // (case, the operation, the input document, the fields the wire must carry)
        let rows: Vec<(&str, &str, Value, Vec<String>)> = vec![
            (
                "a read naming ids, a filter and a page size the model renames nowhere",
                "DescribeVpcs",
                json!({
                    "VpcIds": ["vpc-01234567", "vpc-89abcdef"],
                    "Filters": [{"Name": "cidr", "Values": ["10.0.0.0/16"]}],
                    "MaxResults": 5,
                }),
                vec![
                    "Action=DescribeVpcs".to_string(),
                    format!("Version={VERSION}"),
                    "VpcId.1=vpc-01234567".to_string(),
                    "VpcId.2=vpc-89abcdef".to_string(),
                    "Filter.1.Name=cidr".to_string(),
                    // The one value here that is not of the unreserved set: a field of a form
                    // body is percent-encoded exactly as a query parameter is.
                    "Filter.1.Value.1=10.0.0.0%2F16".to_string(),
                    "MaxResults=5".to_string(),
                ],
            ),
            (
                "a read whose paging members the model DOES rename for this wire",
                "DescribeInstances",
                json!({"InstanceIds": ["i-0123456789abcdef0"], "MaxResults": 5, "NextToken": "n"}),
                vec![
                    "Action=DescribeInstances".to_string(),
                    format!("Version={VERSION}"),
                    "InstanceId.1=i-0123456789abcdef0".to_string(),
                    "MaxResults=5".to_string(),
                    "NextToken=n".to_string(),
                ],
            ),
            (
                "a boolean the model renames for this wire",
                "DescribeTags",
                json!({"DryRun": true}),
                vec![
                    "Action=DescribeTags".to_string(),
                    format!("Version={VERSION}"),
                    "DryRun=true".to_string(),
                ],
            ),
            (
                "a write carrying two lists, one of them a list of structures",
                "CreateTags",
                json!({
                    "Resources": ["vpc-01234567"],
                    "Tags": [{"Key": "Owner", "Value": "discovery"}],
                }),
                vec![
                    "Action=CreateTags".to_string(),
                    format!("Version={VERSION}"),
                    "ResourceId.1=vpc-01234567".to_string(),
                    "Tag.1.Key=Owner".to_string(),
                    "Tag.1.Value=discovery".to_string(),
                ],
            ),
            (
                "a rule naming another group, whose member the model renames",
                "AuthorizeSecurityGroupIngress",
                json!({
                    "GroupId": "sg-01234567",
                    "IpPermissions": [{
                        "IpProtocol": "tcp",
                        "FromPort": 443,
                        "ToPort": 443,
                        "UserIdGroupPairs": [{"GroupId": "sg-89abcdef"}],
                    }],
                }),
                vec![
                    "Action=AuthorizeSecurityGroupIngress".to_string(),
                    format!("Version={VERSION}"),
                    "GroupId=sg-01234567".to_string(),
                    "IpPermissions.1.IpProtocol=tcp".to_string(),
                    "IpPermissions.1.FromPort=443".to_string(),
                    "IpPermissions.1.ToPort=443".to_string(),
                    "IpPermissions.1.Groups.1.GroupId=sg-89abcdef".to_string(),
                ],
            ),
        ];

        for (case, operation, input, expected) in rows {
            let mut laid_out = fields(operation, &input);
            laid_out.sort();
            let mut wanted = expected.clone();
            wanted.sort();
            assert_eq!(
                laid_out, wanted,
                "case {case:?}: expected the fields {wanted:?}, got {laid_out:?}"
            );
        }
    }

    /// What this binding refuses: a name the service's model declares no operation of, and an
    /// input member the named operation does not declare. Neither is sent with anything guessed
    /// at or dropped, and the refusal names what it could not bind.
    #[test]
    fn a_request_this_model_does_not_declare_is_no_call_at_all() {
        // (case, the operation, the input document, the text the refusal must name)
        let rows: Vec<(&str, &str, Value, &str)> = vec![
            (
                "a name no operation of this service carries",
                "DescribeNothingAtAll",
                json!({}),
                "DescribeNothingAtAll",
            ),
            (
                "an input member this operation does not declare",
                "DescribeVpcs",
                json!({"VpcIdentifiers": ["vpc-01234567"]}),
                "VpcIdentifiers",
            ),
        ];

        for (case, operation, input, named) in rows {
            let refused = bound(TOKEN, operation, &input, Dialect::Ec2Query);
            assert!(
                refused
                    .as_ref()
                    .err()
                    .is_some_and(|why| why.contains(named)),
                "case {case:?}: expected a refusal naming {named:?}, got {:?}",
                refused.map(|body| String::from_utf8_lossy(&body).into_owned())
            );
        }
    }
}

