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
    let (de, backend) = client.differentiate(&e, "x", None).unwrap();
    assert!(backend.starts_with("giac "));
    let nf = mathdraw_core::ScalarFunction::new(vec!["x".into()], de).compile().unwrap();
    assert!((nf.eval(&[3.0]).unwrap() - 29.0).abs() < 1e-12);
}
