use mathdraw_cas_worker::{
    protocol::{serve, Request, LIMIT, VERSION},
    GiacCliBackend,
};
use serde_json::{json, Value};
use std::io::{self, BufRead, Read, Write};

fn answer(line: &str, backend: &GiacCliBackend) -> Value {
    let req = match serde_json::from_str::<Request>(line) {
        Ok(r) => r,
        Err(e) => return json!({"v":VERSION,"id":"","ok":false,"error":{"code":"INPUT","message":e.to_string()}}),
    };
    match serve(&req, backend) {
        Ok(result) => json!({"v":VERSION,"id":req.id,"ok":true,"result":result}),
        Err((code, message)) => json!({"v":VERSION,"id":req.id,"ok":false,"error":{"code":code,"message":message}}),
    }
}

fn main() -> io::Result<()> {
    if std::env::args().skip(1).eq(["--version"]) {
        println!("mathdraw-cas-worker {}", env!("CARGO_PKG_VERSION"));
        return Ok(());
    }
    let backend = GiacCliBackend::new();
    let mut input = io::stdin().lock();
    let mut output = io::stdout().lock();
    loop {
        let mut line = String::new();
        input.by_ref().take(LIMIT as u64).read_line(&mut line)?;
        if !line.ends_with('\n') {
            return Ok(());
        }
        let mut bytes = serde_json::to_vec(&answer(&line, &backend))?;
        bytes.push(b'\n');
        if bytes.len() > LIMIT {
            return Err(io::Error::new(io::ErrorKind::InvalidData, "CAS response exceeds frame limit"));
        }
        output.write_all(&bytes)?;
        output.flush()?;
    }
}
