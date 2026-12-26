const CONFIG: &str = r#"
[sentinel]
default_repo = "acme/ops"

[[alert_probe]]
name = "alerts"
matchers = { cluster = "prod" }
identity_labels = ["alertname", "instance"]
min_active_minutes = 5
"#;

#[test]
fn signature_covers_the_exact_body_and_accepts_grafanas_bare_hex() {
    let key = [0x0b; 20];
    let body = b"Hi There";
    let signature = "b0344c61d8db38535ca8afceaf0bf12b881dc200c9833da726e9376c2e32cff7";
    for (secret, payload, header, expected) in [
        (key.as_slice(), body.as_slice(), signature, sentinel::webhook::SignatureCheck::Valid),
        (&key, b"Hi There\n", signature, sentinel::webhook::SignatureCheck::InvalidSignature),
        (b"other secret", body, signature, sentinel::webhook::SignatureCheck::InvalidSignature),
        (b"", body, signature, sentinel::webhook::SignatureCheck::EmptySecret),
        (&key, body, "", sentinel::webhook::SignatureCheck::MalformedHeader),
        (
            &key,
            body,
            &format!("sha256={signature}"),
            sentinel::webhook::SignatureCheck::MalformedHeader,
        ),
        (&key, body, &"g".repeat(64), sentinel::webhook::SignatureCheck::MalformedHeader),
        (
            &key,
            &vec![0; sentinel::webhook::PAYLOAD_BYTES_MAX + 1],
            signature,
            sentinel::webhook::SignatureCheck::PayloadTooLarge,
        ),
    ] {
        assert_eq!(sentinel::webhook::verify_grafana_signature(secret, payload, header), expected);
    }
}

fn alert(name: &str, status: &str) -> serde_json::Value {
    serde_json::json!({
        "status": status,
        "startsAt": "2026-12-14T10:00:00Z",
        "endsAt": "2026-12-14T10:15:00Z",
        "labels": {"cluster": "prod", "alertname": name, "instance": "api"},
        "annotations": {"summary": "test alert"},
        "fingerprint": "grafanas-own-fingerprint",
        "generatorURL": "https://grafana.test/alerting/1"
    })
}

#[test]
fn grouped_alerts_use_the_sweep_identity_matchers_and_per_alert_status() {
    let config = sentinel::config::parse(CONFIG).unwrap();
    let mut ignored = alert("Ignored", "firing");
    ignored["labels"]["cluster"] = "dev".into();
    let mut brief = alert("Brief", "resolved");
    brief["endsAt"] = "2026-12-14T10:01:00Z".into();
    let firing = alert("DiskFull", "firing");
    let resolved = alert("Quiet", "resolved");
    let payload = serde_json::json!({
        "status": "firing",
        "alerts": [firing, resolved, alert("Quiet", "firing"), ignored, brief]
    });
    let now = time::OffsetDateTime::from_unix_timestamp(1_800_000_000).unwrap();
    let observations =
        sentinel::webhook::parse(payload.to_string().as_bytes(), &config, now).unwrap();
    let observations = observations.findings();
    assert_eq!(observations.len(), 2);
    let active =
        observations.iter().find(|item| item.alert().unwrap().ends_at().is_none()).unwrap();
    assert_eq!(
        observations.iter().find(|item| item.alert().unwrap().ends_at().is_some()).unwrap().title(),
        "api: Quiet"
    );
    let mut polled = firing;
    polled["status"] = serde_json::json!({"state": "active"});
    let alerts = sentinel::sources::parse_alerts(&serde_json::to_vec(&[polled]).unwrap()).unwrap();
    let sweep = sentinel::detect::alerts(&config.alert_probes()[0], &alerts, now);
    assert_eq!(active, &sweep[0]);
}

#[test]
fn a_shared_finding_keeps_the_firing_sibling_in_either_group_order() {
    let config = sentinel::config::parse(CONFIG).unwrap();
    let now = time::OffsetDateTime::from_unix_timestamp(1_800_000_000).unwrap();
    let mut firing = alert("DiskFull", "firing");
    firing["labels"]["pod"] = "a".into();
    let mut resolved = alert("DiskFull", "resolved");
    resolved["labels"]["pod"] = "b".into();
    for group in [[&resolved, &firing], [&firing, &resolved]] {
        let body = serde_json::to_vec(&serde_json::json!({"alerts": group})).unwrap();
        let notification = sentinel::webhook::parse(&body, &config, now).unwrap();
        let [finding] = notification.findings() else { panic!("expected one finding") };
        let evidence = finding.alert().unwrap();
        assert_eq!(evidence.instances(), sentinel::finding::AlertInstances::Shared);
        assert!(evidence.ends_at().is_none());
    }
}

#[test]
fn invalid_or_oversized_groups_are_rejected_as_a_whole() {
    let config = sentinel::config::parse(CONFIG).unwrap();
    let now = time::OffsetDateTime::from_unix_timestamp(1_800_000_000).unwrap();
    let mut no_end = alert("NoEnd", "resolved");
    no_end.as_object_mut().unwrap().remove("endsAt");
    let many: Vec<_> = (0..=sentinel::webhook::FINDINGS_MAX)
        .map(|index| alert(&format!("Alert{index}"), "firing"))
        .collect();
    for body in [
        b"{}".to_vec(),
        vec![b' '; sentinel::webhook::PAYLOAD_BYTES_MAX + 1],
        serde_json::to_vec(&serde_json::json!({"alerts": many})).unwrap(),
        serde_json::to_vec(&serde_json::json!({"alerts": [alert("X", "firing"), no_end]})).unwrap(),
        serde_json::to_vec(&serde_json::json!({"alerts": [alert("X", "unknown")]})).unwrap(),
    ] {
        assert!(sentinel::webhook::parse(&body, &config, now).is_err());
    }
}
