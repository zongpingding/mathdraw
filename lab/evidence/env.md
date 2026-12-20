# MathDraw Lab Environment Record

- Source snapshot: `mathdraw-main.zip` (SHA-256 `f92b2e99ec501ec3a9d46f746f64b2e13b36aecfdc58a178b859a74ef6255851`)
- GHC: 9.0.2 (`/usr/bin/ghc`)
- Cabal: not installed in cloud sandbox (isolated `lab/.ghc-pkg-db/` enforces exact `exposed-modules` and `hidden-modules`; `lab/cabal.project` and `lab/mathdraw-lab.cabal` maintained for local Cabal builds)
- Rust / Cargo: 1.100.1 (`target/release/mathdraw-daemon` built via `cargo build --release --workspace --locked`)
- Python: 3.11.2
- PDF/LaTeX tools: `pdfinfo`, `pdftoppm`, `latex`, `dvisvgm`, `giac` available; `typst` not installed (LaTeX formula backend used)
- Delivery Group 1 (`01-03` + single-shot CLI): VERIFIED (user visual sign-off received)
- Delivery Group 2 (`04-06` + Experiment A): VERIFIED (automated + self visual check; awaiting user visual sign-off)
