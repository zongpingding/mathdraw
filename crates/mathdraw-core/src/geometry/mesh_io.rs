use std::collections::HashMap;
use std::path::Path;

use glam::{DVec2, DVec3};
use serde::{Deserialize, Serialize};

use crate::mesh::{MeshVertex, TriMesh3D};

/// Options controlling external 3D mesh import (.obj / .stl).
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub struct MeshImportOpts {
    /// Dihedral angle threshold in degrees below which adjacent faces share smooth normals.
    #[serde(default = "default_crease_angle_deg")]
    pub crease_angle_deg: f64,
    /// When true, ignores file normals and recomputes crease-angle-aware vertex normals.
    #[serde(default)]
    pub recompute_normals: bool,
    /// When true, centers the mesh at the origin and scales its longest bounding-box axis to 2.0.
    #[serde(default)]
    pub normalize_unit: bool,
}

fn default_crease_angle_deg() -> f64 {
    35.0
}

impl Default for MeshImportOpts {
    fn default() -> Self {
        Self {
            crease_angle_deg: default_crease_angle_deg(),
            recompute_normals: false,
            normalize_unit: false,
        }
    }
}

fn quantize_pos(p: DVec3) -> (i64, i64, i64) {
    const S: f64 = 1e5;
    (
        (p.x * S).round() as i64,
        (p.y * S).round() as i64,
        (p.z * S).round() as i64,
    )
}

fn compute_crease_normals(
    positions: &[DVec3],
    uvs: &[DVec2],
    tris: &[[usize; 3]],
    crease_angle_deg: f64,
) -> TriMesh3D {
    let cos_thresh = crease_angle_deg.clamp(0.0, 180.0).to_radians().cos();
    let mut face_normals = Vec::with_capacity(tris.len());
    let mut face_areas = Vec::with_capacity(tris.len());
    let mut buckets: HashMap<(i64, i64, i64), Vec<usize>> = HashMap::new();

    for (fi, &[i0, i1, i2]) in tris.iter().enumerate() {
        let p0 = positions[i0];
        let p1 = positions[i1];
        let p2 = positions[i2];
        let cross = (p1 - p0).cross(p2 - p0);
        let area = cross.length();
        let fnrm = if area > 1e-12 {
            cross / area
        } else {
            DVec3::Z
        };
        face_normals.push(fnrm);
        face_areas.push(area.max(1e-12));
        for &idx in &[i0, i1, i2] {
            buckets.entry(quantize_pos(positions[idx])).or_default().push(fi);
        }
    }

    let mut vertices = Vec::with_capacity(tris.len() * 3);
    let mut indices = Vec::with_capacity(tris.len());
    for (fi, &[i0, i1, i2]) in tris.iter().enumerate() {
        let fnrm = face_normals[fi];
        let base = vertices.len();
        for &idx in &[i0, i1, i2] {
            let pos = positions[idx];
            let mut acc = DVec3::ZERO;
            if let Some(adj) = buckets.get(&quantize_pos(pos)) {
                for &afi in adj {
                    if fnrm.dot(face_normals[afi]) >= cos_thresh {
                        acc += face_normals[afi] * face_areas[afi];
                    }
                }
            }
            let n = if acc.length_squared() > 1e-12 {
                acc.normalize()
            } else {
                fnrm
            };
            let uv = uvs.get(idx).copied().unwrap_or(DVec2::ZERO);
            vertices.push(MeshVertex { pos, normal: n, uv });
        }
        indices.push([base, base + 1, base + 2]);
    }

    TriMesh3D {
        vertices,
        indices,
        vertex_colors: None,
        host: None,
    }
}

fn normalize_mesh_unit(mesh: &mut TriMesh3D) {
    if mesh.vertices.is_empty() {
        return;
    }
    let (bmin_arr, bmax_arr) = mesh.bounding_box();
    let bmin = DVec3::from_array(bmin_arr);
    let bmax = DVec3::from_array(bmax_arr);
    let center = 0.5 * (bmin + bmax);
    let extent = bmax - bmin;
    let max_dim = extent.x.max(extent.y).max(extent.z);
    let scale = if max_dim > 1e-12 { 2.0 / max_dim } else { 1.0 };
    for v in &mut mesh.vertices {
        v.pos = (v.pos - center) * scale;
    }
}

fn resolve_obj_index(raw: i64, len: usize) -> Result<usize, String> {
    if raw > 0 {
        let idx = (raw - 1) as usize;
        if idx < len {
            return Ok(idx);
        }
    } else if raw < 0 {
        let rev = (-raw) as usize;
        if rev <= len {
            return Ok(len - rev);
        }
    }
    Err(format!("OBJ index {} out of bounds (len={})", raw, len))
}

fn parse_obj_face_vertex(token: &str) -> Result<(i64, Option<i64>, Option<i64>), String> {
    let parts: Vec<&str> = token.split('/').collect();
    let v_idx = parts[0]
        .parse::<i64>()
        .map_err(|_| format!("invalid OBJ vertex index: {}", token))?;
    let vt_idx = if parts.len() > 1 && !parts[1].is_empty() {
        Some(
            parts[1]
                .parse::<i64>()
                .map_err(|_| format!("invalid OBJ uv index: {}", token))?,
        )
    } else {
        None
    };
    let vn_idx = if parts.len() > 2 && !parts[2].is_empty() {
        Some(
            parts[2]
                .parse::<i64>()
                .map_err(|_| format!("invalid OBJ normal index: {}", token))?,
        )
    } else {
        None
    };
    Ok((v_idx, vt_idx, vn_idx))
}

/// Parses Wavefront .obj text bytes into a TriMesh3D.
pub fn parse_obj_bytes(bytes: &[u8], opts: MeshImportOpts) -> Result<TriMesh3D, String> {
    let text = std::str::from_utf8(bytes).map_err(|e| format!("OBJ UTF-8 error: {}", e))?;
    let mut raw_pos: Vec<DVec3> = Vec::new();
    let mut raw_uv: Vec<DVec2> = Vec::new();
    let mut raw_nrm: Vec<DVec3> = Vec::new();
    let mut out_pos: Vec<DVec3> = Vec::new();
    let mut out_uv: Vec<DVec2> = Vec::new();
    let mut out_nrm: Vec<DVec3> = Vec::new();
    let mut tris: Vec<[usize; 3]> = Vec::new();
    let mut all_have_normals = true;

    for raw_line in text.lines() {
        let line = raw_line.split('#').next().unwrap_or("").trim();
        if line.is_empty() {
            continue;
        }
        let mut it = line.split_whitespace();
        let Some(tag) = it.next() else {
            continue;
        };
        match tag {
            "v" => {
                let coords: Vec<f64> = it.take(3).filter_map(|s| s.parse::<f64>().ok()).collect();
                if coords.len() == 3 {
                    raw_pos.push(DVec3::new(coords[0], coords[1], coords[2]));
                }
            }
            "vt" => {
                let coords: Vec<f64> = it.take(2).filter_map(|s| s.parse::<f64>().ok()).collect();
                if coords.len() >= 2 {
                    raw_uv.push(DVec2::new(coords[0], coords[1]));
                }
            }
            "vn" => {
                let coords: Vec<f64> = it.take(3).filter_map(|s| s.parse::<f64>().ok()).collect();
                if coords.len() == 3 {
                    raw_nrm.push(DVec3::new(coords[0], coords[1], coords[2]).normalize_or_zero());
                }
            }
            "f" => {
                let tokens: Vec<&str> = it.collect();
                if tokens.len() < 3 {
                    continue;
                }
                let mut poly = Vec::with_capacity(tokens.len());
                for tok in tokens {
                    let (vi, vti, vni) = parse_obj_face_vertex(tok)?;
                    let p = raw_pos[resolve_obj_index(vi, raw_pos.len())?];
                    let uv = match vti {
                        Some(ti) => raw_uv[resolve_obj_index(ti, raw_uv.len())?],
                        None => DVec2::ZERO,
                    };
                    let n = match vni {
                        Some(ni) => raw_nrm[resolve_obj_index(ni, raw_nrm.len())?],
                        None => {
                            all_have_normals = false;
                            DVec3::ZERO
                        }
                    };
                    let idx = out_pos.len();
                    out_pos.push(p);
                    out_uv.push(uv);
                    out_nrm.push(n);
                    poly.push(idx);
                }
                for k in 1..(poly.len() - 1) {
                    tris.push([poly[0], poly[k], poly[k + 1]]);
                }
            }
            _ => {}
        }
    }

    if tris.is_empty() {
        return Err("OBJ contains no triangles".to_string());
    }

    let mut mesh = if opts.recompute_normals || !all_have_normals {
        compute_crease_normals(&out_pos, &out_uv, &tris, opts.crease_angle_deg)
    } else {
        let vertices = out_pos
            .into_iter()
            .zip(out_nrm)
            .zip(out_uv)
            .map(|((pos, normal), uv)| MeshVertex { pos, normal, uv })
            .collect();
        TriMesh3D {
            vertices,
            indices: tris,
            vertex_colors: None,
            host: None,
        }
    };

    if opts.normalize_unit {
        normalize_mesh_unit(&mut mesh);
    }
    Ok(mesh)
}

fn parse_binary_stl(bytes: &[u8]) -> Result<(Vec<DVec3>, Vec<[usize; 3]>), String> {
    if bytes.len() < 84 {
        return Err("binary STL shorter than 84-byte header".to_string());
    }
    let count = u32::from_le_bytes([bytes[80], bytes[81], bytes[82], bytes[83]]) as usize;
    let expected = 84 + count * 50;
    if bytes.len() != expected {
        return Err(format!(
            "binary STL size mismatch: got {} bytes, expected {}",
            bytes.len(),
            expected
        ));
    }
    let read_f32 = |off: usize| -> f64 {
        f32::from_le_bytes([bytes[off], bytes[off + 1], bytes[off + 2], bytes[off + 3]]) as f64
    };
    let mut positions = Vec::with_capacity(count * 3);
    let mut tris = Vec::with_capacity(count);
    for i in 0..count {
        let base_off = 84 + i * 50 + 12; // skip 12-byte facet normal
        let v0 = DVec3::new(
            read_f32(base_off),
            read_f32(base_off + 4),
            read_f32(base_off + 8),
        );
        let v1 = DVec3::new(
            read_f32(base_off + 12),
            read_f32(base_off + 16),
            read_f32(base_off + 20),
        );
        let v2 = DVec3::new(
            read_f32(base_off + 24),
            read_f32(base_off + 28),
            read_f32(base_off + 32),
        );
        let idx = positions.len();
        positions.push(v0);
        positions.push(v1);
        positions.push(v2);
        tris.push([idx, idx + 1, idx + 2]);
    }
    Ok((positions, tris))
}

fn parse_ascii_stl(bytes: &[u8]) -> Result<(Vec<DVec3>, Vec<[usize; 3]>), String> {
    let text = std::str::from_utf8(bytes).map_err(|e| format!("ASCII STL UTF-8 error: {}", e))?;
    let mut positions = Vec::new();
    let mut tris = Vec::new();
    let mut cur: Vec<DVec3> = Vec::with_capacity(3);
    for raw_line in text.lines() {
        let line = raw_line.trim();
        if let Some(rest) = line.strip_prefix("vertex ") {
            let coords: Vec<f64> = rest
                .split_whitespace()
                .take(3)
                .filter_map(|s| s.parse::<f64>().ok())
                .collect();
            if coords.len() == 3 {
                cur.push(DVec3::new(coords[0], coords[1], coords[2]));
                if cur.len() == 3 {
                    let idx = positions.len();
                    positions.extend_from_slice(&cur);
                    tris.push([idx, idx + 1, idx + 2]);
                    cur.clear();
                }
            }
        }
    }
    if tris.is_empty() {
        return Err("ASCII STL contains no triangles".to_string());
    }
    Ok((positions, tris))
}

/// Parses ASCII or Binary .stl bytes into a TriMesh3D with crease-angle-aware smooth normals.
pub fn parse_stl_bytes(bytes: &[u8], opts: MeshImportOpts) -> Result<TriMesh3D, String> {
    let is_exact_binary = if bytes.len() >= 84 {
        let count = u32::from_le_bytes([bytes[80], bytes[81], bytes[82], bytes[83]]) as usize;
        count > 0 && bytes.len() == 84 + count * 50
    } else {
        false
    };
    let (positions, tris) = if is_exact_binary {
        parse_binary_stl(bytes)?
    } else {
        parse_ascii_stl(bytes).or_else(|_| parse_binary_stl(bytes))?
    };
    let mut mesh = compute_crease_normals(&positions, &[], &tris, opts.crease_angle_deg);
    if opts.normalize_unit {
        normalize_mesh_unit(&mut mesh);
    }
    Ok(mesh)
}

/// Loads a 3D mesh file (.obj or .stl) from disk into a TriMesh3D.
pub fn load_mesh_file(path: &Path, opts: MeshImportOpts) -> Result<TriMesh3D, String> {
    let bytes =
        std::fs::read(path).map_err(|e| format!("failed to read {}: {}", path.display(), e))?;
    let ext = path
        .extension()
        .and_then(|s| s.to_str())
        .map(|s| s.to_ascii_lowercase())
        .unwrap_or_default();
    match ext.as_str() {
        "obj" => parse_obj_bytes(&bytes, opts),
        "stl" => parse_stl_bytes(&bytes, opts),
        _ => Err(format!(
            "unsupported 3D mesh format '{}' (supported: .obj, .stl)",
            ext
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_obj_quad_and_negative_indices() {
        let obj = b"
v 0 0 0
v 2 0 0
v 2 2 0
v 0 2 0
f -4 -3 -2 -1
";
        let mesh = parse_obj_bytes(
            obj,
            MeshImportOpts {
                normalize_unit: true,
                ..MeshImportOpts::default()
            },
        )
        .unwrap();
        assert_eq!(mesh.indices.len(), 2);
        let (bmin, bmax) = mesh.bounding_box();
        assert!((bmax[0] - bmin[0] - 2.0).abs() < 1e-6);
    }

    #[test]
    fn parse_binary_and_ascii_stl() {
        let mut bin = vec![0u8; 84 + 50];
        bin[80..84].copy_from_slice(&1u32.to_le_bytes());
        let coords: [f32; 12] = [
            0.0, 0.0, 1.0, // normal
            0.0, 0.0, 0.0, // v0
            1.0, 0.0, 0.0, // v1
            0.0, 1.0, 0.0, // v2
        ];
        for (i, c) in coords.iter().enumerate() {
            bin[84 + i * 4..84 + (i + 1) * 4].copy_from_slice(&c.to_le_bytes());
        }
        let m_bin = parse_stl_bytes(&bin, MeshImportOpts::default()).unwrap();
        assert_eq!(m_bin.indices.len(), 1);
        assert!((m_bin.vertices[0].normal.z - 1.0).abs() < 1e-6);

        let ascii = b"solid tri
facet normal 0 0 1
  outer loop
    vertex 0 0 0
    vertex 1 0 0
    vertex 0 1 0
  endloop
endfacet
endsolid tri
";
        let m_asc = parse_stl_bytes(ascii, MeshImportOpts::default()).unwrap();
        assert_eq!(m_asc.indices.len(), 1);
    }
}
