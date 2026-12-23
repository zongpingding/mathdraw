mod checks;
mod runtime;

use mathdraw_cas_worker::CasWorkerClient;
use mathdraw_core::FormulaBackend;
use mathdraw_daemon::CORE_RPC_VERSION;
use std::env;
use std::io::IsTerminal;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};
use std::time::{Duration, Instant};

const VERSION: &str = env!("CARGO_PKG_VERSION");
const CAS_PROTOCOL_VERSION: u8 = mathdraw_cas_worker::VERSION;
const HELP: &str = "Usage: mathdraw --help | --version
       mathdraw daemon [--socket PATH] [--max-cache-mb N] [--cas-timeout-ms N] [--cas-adapter /PATH]
       mathdraw --check [--strict] [--color auto|always|never] [--cas-adapter /PATH]
       mathdraw wrap-html <IN.mdva> <OUT.html> [--title TITLE]";

struct Options {
    strict: bool,
    color: bool,
    adapter: Option<PathBuf>,
}

fn options(args: &[String]) -> Result<Options, String> {
    let mut color = "auto";
    let mut adapter = None;
    let mut strict = false;
    let mut it = args.iter();
    while let Some(opt) = it.next() {
        match opt.as_str() {
            "--color" => color = it.next().ok_or("missing color")?,
            "--strict" => strict = true,
            "--cas-adapter" => {
                adapter = Some(PathBuf::from(
                    it.next().filter(|v| Path::new(v).is_absolute()).ok_or("expected absolute adapter path")?,
                ))
            }
            _ => return Err(format!("unknown option: {opt}")),
        }
    }
    let color = match color {
        "always" => true,
        "never" => false,
        "auto" => {
            std::io::stdout().is_terminal()
                && env::var_os("NO_COLOR").is_none_or(|s| s.is_empty())
                && env::var("TERM").as_deref() != Ok("dumb")
        }
        _ => return Err("invalid --color".into()),
    };
    Ok(Options { strict, color, adapter })
}

struct Report {
    options: Options,
    passed: u32,
    warnings: u32,
    failed: u32,
    skipped: u32,
}

impl Report {
    fn line(&self, label: &str, code: u8, name: &str, msg: &str) {
        let tag = if self.options.color { format!("\x1b[{code}m[{label}]\x1b[0m") } else { format!("[{label}]") };
        println!("{tag} {name}  {msg}");
    }

    fn check<T>(&mut self, name: &str, optional: bool, job: impl FnOnce() -> Result<T, String>) -> Option<T> {
        let start = Instant::now();
        let result = job();
        let elapsed = format!("{} ms", start.elapsed().as_millis());
        match result {
            Ok(value) => {
                self.passed += 1;
                self.line("PASS", 32, name, &elapsed);
                Some(value)
            }
            Err(e) => {
                let msg = format!("{elapsed}  {e}");
                if optional && !self.options.strict {
                    self.warnings += 1;
                    self.line("WARN", 33, name, &msg);
                } else {
                    self.failed += 1;
                    self.line("FAIL", 31, name, &msg);
                }
                None
            }
        }
    }
}

fn check(dir: &Path, opts: Options) -> ExitCode {
    let deadline = Instant::now() + Duration::from_secs(150);
    let adapter = opts.adapter.clone();
    let mut report = Report { options: opts, passed: 0, warnings: 0, failed: 0, skipped: 0 };
    println!("MathDraw {VERSION}  |  {}", dir.display());
    let share = report.check("Runtime / components", false, || runtime::components(dir));
    let giac =
        env::split_paths(&env::var_os("PATH").unwrap_or_default()).map(|dir| dir.join("giac")).find(|p| p.is_file());
    println!("Giac executable  {}", giac.unwrap_or_else(|| "missing from PATH".into()).display());
    let mut cas_ready = true;
    for (label, path) in [("Giac", Some(dir.join("mathdraw-cas-worker"))), ("Adapter", adapter.clone())] {
        let Some(path) = path else { continue };
        let name = format!("Symbolic / {label} ({})", path.display());
        let mut client = CasWorkerClient::new(path);
        let result = report.check(&name, false, || {
            client.check(true).map(str::to_string).map_err(|e| format!("{e}. Check the adapter, Giac and PATH."))
        });
        if let Some(identity) = result {
            println!("  {identity}")
        } else {
            cas_ready = false
        }
    }
    report.check("Geometry / transform, cut, boolean, SSI", false, checks::geometry);
    report.check("Rendering / HLR, shading, transparency", false, checks::render);
    for backend in [FormulaBackend::LaTeX, FormulaBackend::Typst] {
        report.check(&format!("Typesetting / {backend:?}"), true, || {
            checks::formula(backend).map_err(|e| format!("{e}. Check {backend:?} tools and fonts."))
        });
    }
    let service = if cas_ready && share.is_some() {
        report.check("Runtime / socket and sessions", false, || runtime::Service::start(dir, adapter.as_deref()))
    } else {
        None
    };
    if let (Some(service), Some(share)) = (service, share) {
        let result =
            report.check("Haskell / offline Cabal and MathDraw.Core", false, || service.example(&share, deadline));
        if result.is_some() {
            report.check("Export / PDF, SVG, GLB", false, || checks::exports(service.dir.path()));
        } else {
            report.skipped += 1;
            report.line("SKIP", 33, "Export", "Haskell example failed");
        }
    } else {
        report.skipped += 1;
        report.line("SKIP", 33, "Haskell and export", "runtime unavailable");
    }
    if Instant::now() >= deadline {
        report.line("FAIL", 31, "Runtime", "150 s check deadline exceeded");
        report.failed += 1;
    }
    println!(
        "{} passed, {} warnings, {} failed, {} skipped",
        report.passed, report.warnings, report.failed, report.skipped
    );
    if report.failed == 0 && report.skipped == 0 {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    }
}

fn wrap_html(args: &[String]) -> Result<(), String> {
    let mut positional: Vec<&str> = Vec::new();
    let mut title: Option<String> = None;
    let mut it = args.iter();
    while let Some(arg) = it.next() {
        if arg == "--title" {
            let val = it.next().ok_or("missing value for --title")?;
            title = Some(val.clone());
        } else if arg.starts_with('-') {
            return Err(format!("unknown option: {arg}"));
        } else {
            positional.push(arg.as_str());
        }
    }
    if positional.len() != 2 {
        return Err("expected <IN.mdva> <OUT.html>".into());
    }
    let in_path = Path::new(positional[0]);
    let out_path = Path::new(positional[1]);
    let title = title
        .unwrap_or_else(|| in_path.file_stem().and_then(|s| s.to_str()).unwrap_or("MathDraw Animation").to_string());
    let dir = out_path.parent().filter(|p| !p.as_os_str().is_empty()).unwrap_or(Path::new("."));
    std::fs::create_dir_all(dir).map_err(|e| format!("failed to create output dir: {e}"))?;
    let mut tmp = tempfile::NamedTempFile::new_in(dir).map_err(|e| format!("failed to create temp file: {e}"))?;
    let reader = std::io::BufReader::new(
        std::fs::File::open(in_path).map_err(|e| format!("failed to open {}: {e}", in_path.display()))?,
    );
    mathdraw_export::write_self_contained_html_from_reader(reader, std::io::BufWriter::new(tmp.as_file_mut()), &title)
        .map_err(|e| format!("failed to wrap HTML: {e}"))?;
    tmp.as_file().sync_all().map_err(|e| format!("failed to sync temp file: {e}"))?;
    tmp.persist(out_path).map_err(|e| format!("failed to publish {}: {}", out_path.display(), e.error))?;
    Ok(())
}

fn main() -> ExitCode {
    let args: Vec<_> = env::args().skip(1).collect();
    let Ok(exe) = env::current_exe() else { return ExitCode::FAILURE };
    let dir = exe.parent().unwrap();
    match args.first().map(String::as_str) {
        Some("--help") | None if args.len() <= 1 => println!("{HELP}"),
        Some("--version") if args.len() == 1 => {
            println!("MathDraw {VERSION} (Core RPC {CORE_RPC_VERSION}, CAS {CAS_PROTOCOL_VERSION})")
        }
        Some("wrap-html") => match wrap_html(&args[1..]) {
            Ok(()) => {}
            Err(e) => {
                eprintln!("{e}\n{HELP}");
                return ExitCode::from(2);
            }
        },
        Some("daemon") => {
            let e = Command::new(dir.join("mathdraw-daemon")).args(&args[1..]).exec();
            eprintln!("cannot launch daemon: {e}");
            return ExitCode::FAILURE;
        }
        Some("--check") => match options(&args[1..]) {
            Ok(opts) => return check(dir, opts),
            Err(e) => {
                eprintln!("{e}\n{HELP}");
                return ExitCode::from(2);
            }
        },
        _ => {
            eprintln!("{HELP}");
            return ExitCode::from(2);
        }
    }
    ExitCode::SUCCESS
}
