use mathdraw_cas_worker::{protocol::expression, CasWorkerClient};
use std::{path::PathBuf, time::Duration};

fn official() -> CasWorkerClient {
    CasWorkerClient::new(PathBuf::from(env!("CARGO_BIN_EXE_mathdraw-cas-worker")))
}

#[test]
fn giac_solves_successive_queries() {
    let mut client = official();
    assert!(client.check(true).unwrap().starts_with("giac "));
}

#[test]
fn malformed_inputs_are_rejected() {
    for source in ["x; y", "x=1=2", "x:=0", "f(x)", "x\"", "sqrt(z", &"-".repeat(512)] {
        assert!(expression(source).is_err());
    }
}

#[test]
fn adapter_failure_uses_giac_and_skips_cache() {
    let mut client = official();
    client.attach(CasWorkerClient::new("/bin/false".into()));
    let expr = [expression("x*y").unwrap(), expression("z").unwrap()];
    let out = client.solve(&expr, None, 1e-9).unwrap();
    assert_eq!(out.points, vec![[0.; 3]]);
    assert!(out.backend.starts_with("giac "));
    assert!(!out.cacheable);
}

#[test]
fn official_giac_reports_identity_and_is_cacheable() {
    let mut client = official();
    let expr = [expression("x*y").unwrap(), expression("z").unwrap()];
    let out = client.solve(&expr, None, 1e-9).unwrap();
    assert_eq!(out.points, vec![[0.; 3]]);
    assert!(out.backend.starts_with("giac "));
    assert!(out.cacheable);
}

#[test]
fn custom_adapter_success_reports_adapter_identity_and_is_cacheable() {
    use std::os::unix::fs::PermissionsExt;
    let tmp = tempfile::tempdir().unwrap();
    let file = tmp.path().join("proxy");
    std::fs::write(
        &file,
        format!(
            "#!/bin/sh\nexport DISPLAY=:9999 MATHDRAW_CAS_WORKER='{}'\nexec '{}/../../examples/cas/cas_adapter.py'\n",
            env!("CARGO_BIN_EXE_mathdraw-cas-worker"),
            env!("CARGO_MANIFEST_DIR")
        ),
    )
    .unwrap();
    std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o700)).unwrap();
    let mut client = official();
    client.attach(CasWorkerClient::new(file));
    let expr = [expression("x*y").unwrap(), expression("z").unwrap()];
    let out = client.solve(&expr, None, 1e-9).unwrap();
    assert_eq!(out.points, vec![[0.; 3]]);
    assert!(out.backend.starts_with("example-giac "));
    assert!(out.cacheable);
}

#[test]
fn broken_adapters_fail_closed() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("adapter");
    use std::os::unix::fs::PermissionsExt;
    for response in [
        r#"{"v":1,"id":"1","ok":true,"result":{}}"#,
        r#"{"v":2,"id":"wrong","ok":true,"result":{}}"#,
        r#"{"v":2,"id":"1","ok":true,"result":{"backend":"bad","version":"0","ops":[],"expression_schema":1}}"#,
        r#"{"v":2,"id":"1","ok":true"#,
    ] {
        std::fs::write(&file, format!("#!/bin/sh\nread -r line\necho '{response}'\n")).unwrap();
        std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o700)).unwrap();
        assert!(CasWorkerClient::new(file.clone()).check(true).is_err());
    }
}

#[test]
fn timeout_stops_descendant() {
    use std::os::unix::fs::PermissionsExt;
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("adapter");
    std::fs::write(
        &file,
        r#"#!/bin/sh
cd "$(dirname "$0")"
sleep 30 &
echo $! > child
wait
"#,
    )
    .unwrap();
    std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o700)).unwrap();
    let mut c = CasWorkerClient::with_timeout(file, Duration::from_millis(250));
    assert!(c.check(false).is_err());
    let pid = std::fs::read_to_string(dir.path().join("child")).unwrap();
    for _ in 0..50 {
        let stat = std::fs::read_to_string(format!("/proc/{}/stat", pid.trim()));
        if stat.is_err() || stat.unwrap().contains(") Z ") {
            return;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    panic!("adapter descendant still running")
}

#[test]
fn proxy_passes_the_official_contract() {
    use std::os::unix::fs::PermissionsExt;
    let tmp = tempfile::tempdir().unwrap();
    let file = tmp.path().join("proxy");
    std::fs::write(
        &file,
        format!(
            "#!/bin/sh\nexport DISPLAY=:9999 MATHDRAW_CAS_WORKER='{}'\nexec '{}/../../examples/cas/cas_adapter.py'\n",
            env!("CARGO_BIN_EXE_mathdraw-cas-worker"),
            env!("CARGO_MANIFEST_DIR")
        ),
    )
    .unwrap();
    std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o700)).unwrap();
    assert!(CasWorkerClient::new(file).check(true).unwrap().starts_with("example-giac "));
}

#[test]
fn rejects_spurious_solutions() {
    use mathdraw_core::validate_ssi_singularity_candidates;
    let expr = [expression("x*y").unwrap(), expression("z").unwrap()];
    for point in [[f64::NAN, 0., 0.], [0., 0., 1.], [0., 1., 0.]] {
        assert!(validate_ssi_singularity_candidates(vec![point], &expr[0], &expr[1], 1e-8).is_err())
    }
}

#[test]
fn protocol_v2_reports_completeness_and_supports_differentiate() {
    let mut client = official();
    let expr = [expression("x*y").unwrap(), expression("z").unwrap()];
    let out = client.solve(&expr, None, 1e-9).unwrap();
    assert_eq!(out.completeness, mathdraw_cas_worker::Completeness::CandidatesOnly);

    let e = mathdraw_core::Expr::parse("x^3 + 2*x", Some(&["x"])).unwrap();
    let diff_out = client.differentiate(&e, "x", None).unwrap();
    assert!(diff_out.backend.starts_with("giac "));
    assert_eq!(diff_out.completeness, mathdraw_cas_worker::Completeness::Exact);
    let nf = mathdraw_core::ScalarFunction::new(vec!["x".into()], diff_out.expr).unwrap().compile().unwrap();
    assert!((nf.eval(&[3.0]).unwrap() - 29.0).abs() < 1e-12);
}

#[test]
fn f12_strict_decoding_rejects_missing_completeness_incomplete_and_mismatched_payload() {
    use std::os::unix::fs::PermissionsExt;
    let expr = [expression("x*y").unwrap(), expression("z").unwrap()];
    let hello = r#"{"v":2,"id":"1","ok":true,"result":{"backend":"mock","version":"1","ops":["ssi.singularities"],"expression_schema":1}}"#;
    for (label, body) in [
        ("missing-completeness", r#"{"v":2,"id":"2","ok":true,"result":{"points":[[0,0,0]]}}"#),
        (
            "unknown-completeness",
            r#"{"v":2,"id":"2","ok":true,"result":{"points":[[0,0,0]],"completeness":"partial"}}"#,
        ),
        ("incomplete-result", r#"{"v":2,"id":"2","ok":true,"result":{"points":[],"completeness":"incomplete"}}"#),
        ("mismatched-op-payload", r#"{"v":2,"id":"2","ok":true,"result":{"expr":"2*x","completeness":"exact"}}"#),
    ] {
        let dir = tempfile::tempdir().unwrap();
        let script = dir.path().join(label);
        let content = format!("#!/bin/sh\nread -r _\nprintf '%s\\n' '{hello}'\nread -r _\nprintf '%s\\n' '{body}'\n");
        std::fs::write(&script, content).unwrap();
        std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o700)).unwrap();
        let mut client = CasWorkerClient::new(script);
        assert!(client.solve(&expr, None, 1e-8).is_err(), "{label} must be rejected");
    }
}

#[test]
fn f12_atomic_handshake_recovers_after_malformed_first_attempt() {
    use std::os::unix::fs::PermissionsExt;
    let dir = tempfile::tempdir().unwrap();
    let flag = dir.path().join("seen");
    let script = dir.path().join("flaky-hello");
    let bad_hello = r#"{"v":2,"id":"1","ok":true,"result":{"backend":"bad"}}"#;
    let content = format!(
        "#!/bin/sh\nif [ ! -f '{}' ]; then touch '{}'; read -r _; printf '%s\\n' '{bad_hello}'; exit 0; fi\nexec '{}'\n",
        flag.display(),
        flag.display(),
        env!("CARGO_BIN_EXE_mathdraw-cas-worker"),
    );
    std::fs::write(&script, content).unwrap();
    std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o700)).unwrap();
    let expr = [expression("x*y").unwrap(), expression("z").unwrap()];
    let mut client = CasWorkerClient::new(script);
    assert!(client.solve(&expr, None, 1e-8).is_err(), "first malformed handshake must fail");
    let ok = client.solve(&expr, None, 1e-8).expect("second attempt must respawn cleanly");
    assert_eq!(ok.points.len(), 1);
}

#[test]
fn malformed_derivative_restarts_before_next_request() {
    use std::os::unix::fs::PermissionsExt;
    for bad in ["y", "("] {
        let dir = tempfile::tempdir().unwrap();
        let script = dir.path().join("differentiate");
        let hello = r#"{"v":2,"id":"1","ok":true,"result":{"backend":"mock","version":"1","ops":["expr.differentiate"],"expression_schema":1}}"#;
        let reply = format!(r#"{{"v":2,"id":"2","ok":true,"result":{{"expr":"{bad}","completeness":"exact"}}}}"#);
        let flag = dir.path().join("used");
        let body=format!("#!/bin/sh\nif [ -f '{0}' ]; then exec '{1}'; fi\ntouch '{0}'\nread -r _\necho '{hello}'\nread -r _\necho '{reply}'\n",flag.display(),env!("CARGO_BIN_EXE_mathdraw-cas-worker"));
        std::fs::write(&script, body).unwrap();
        std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o700)).unwrap();
        let mut client = CasWorkerClient::new(script);
        let expr = expression("x*x").unwrap();
        let error = client.differentiate(&expr, "x", None).unwrap_err();
        assert!(error.contains("invalid derivative"), "{error}");
        let good = client.differentiate(&expr, "x", None).unwrap();
        assert!(good.backend.starts_with("giac "));
    }
}
