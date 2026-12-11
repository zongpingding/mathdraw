use std::io::{self, BufRead, Write};

use mathdraw_cas_worker::{CasRequest, CasResponse, GiacCliBackend, SymbolicBackend};

fn handle_request(req: CasRequest, backend: &dyn SymbolicBackend) -> CasResponse {
    let CasRequest::FindSsiSingularities { eq1, eq2 } = req;
    match backend.find_ssi_singularities(&eq1, &eq2) {
        Ok(points) => CasResponse::Points { points },
        Err(message) => CasResponse::Err { message },
    }
}

fn handle_line(line: &str, backend: &dyn SymbolicBackend) -> CasResponse {
    match serde_json::from_str::<CasRequest>(line.trim()) {
        Ok(req) => handle_request(req, backend),
        Err(e) => CasResponse::Err {
            message: e.to_string(),
        },
    }
}

fn main() {
    let backend = GiacCliBackend::new();
    let stdin = io::stdin();
    let mut stdout = io::stdout();

    for line in stdin.lock().lines().map_while(Result::ok) {
        if line.trim().is_empty() {
            continue;
        }
        let resp = handle_line(&line, &backend);
        if let Ok(encoded) = serde_json::to_string(&resp) {
            let _ = writeln!(stdout, "{}", encoded);
            let _ = stdout.flush();
        }
    }
}
