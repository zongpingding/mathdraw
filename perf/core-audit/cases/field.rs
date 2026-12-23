use mathdraw_core::{mesh_from_field3_par, Field3Spec, FieldBoundaryMode, MeshSdfAccel, SdfSignMode};

fn main() {
    let args: Vec<_> = std::env::args().collect();
    let n: usize = args[1].parse().unwrap();
    let threads: usize = args[2].parse().unwrap();
    let spec = Field3Spec { nx: n, ny: n, nz: n, min: [-1.; 3], max: [1.; 3] };
    let bytes: Vec<u8> = (0..n.pow(3))
        .flat_map(|i| {
            let parity = (i % n + i / n % n + i / n / n) % 2;
            (2. * parity as f64 - 1.).to_le_bytes()
        })
        .collect();
    match mesh_from_field3_par(spec, 0., FieldBoundaryMode::Open, &bytes, threads) {
        Ok(mesh) => {
            let accel = MeshSdfAccel::build(&mesh, SdfSignMode::WindingNumber).unwrap();
            let p = mesh.vertices[0].pos * 3.;
            let err = accel.eval_point(p, SdfSignMode::Pseudonormal).unwrap_err();
            println!("{err}");
            assert_eq!(err.code, "SDF_MODE_MISMATCH");
        }
        Err(err) => {
            println!("{err}");
            assert_eq!(err.code, "MESH_BUDGET_EXCEEDED");
        }
    }
}
