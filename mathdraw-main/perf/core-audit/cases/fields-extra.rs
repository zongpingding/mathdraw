use mathdraw_core::{mesh_from_field3, mesh_from_implicit_par, Field3Spec, FieldBoundaryMode};

fn main() {
    let spec = Field3Spec { nx: 2, ny: 2, nz: 2, min: [0.; 3], max: [1.; 3] };
    for (name, level, lo, hi) in [
        ("control", 0.0_f64, -1.0_f64, 1.0_f64),
        ("residual overflow", 1.0e308, -1.0e308, 1.5e308),
    ] {
        let data = [lo, hi].repeat(4).into_iter().flat_map(f64::to_le_bytes).collect::<Vec<_>>();
        let result = mesh_from_field3(spec, level, FieldBoundaryMode::Open, &data);
        println!("{name}: {:?}", result.map(|m| m.indices.len()));
    }
    let grid = Field3Spec { nx: 6, ny: 6, nz: 6, ..spec };
    for steps in [0, 4] {
        let m = mesh_from_implicit_par("x^2+y^2+z^2-1.2", grid, 0., FieldBoundaryMode::Open, steps, 1).unwrap();
        let max = m.vertices.iter().map(|v| v.pos.max_element()).fold(0.0, f64::max);
        println!("unit box, steps={steps}, max coordinate={max}");
    }
}
