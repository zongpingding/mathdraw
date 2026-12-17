use mathdraw_core::{SphereSpec,build_polyhedron};
use std::time::Instant;
fn main(){
    let mut it=include_str!("in").split_whitespace();
    let mut cones=vec![];
    for _ in 0..4 {
        let verts=(0..it.next().unwrap().parse::<usize>().unwrap()).map(|_|DVec3::from_array(std::array::from_fn(|_|it.next().unwrap().parse().unwrap()))).collect::<Vec<_>>();
        let faces=(0..it.next().unwrap().parse::<usize>().unwrap()).map(|_|(0..3).map(|_|it.next().unwrap().parse::<usize>().unwrap()).collect::<Vec<_>>()).collect::<Vec<_>>();
        cones.push(build_polyhedron(&verts,&faces).unwrap());
    }
    let s=BoolSpec{solver:GeometrySolver::Manifold,crease_angle_deg:35.};
    let sphere=|radius,u_segs,v_segs|TriMesh3D::sphere(SphereSpec{radius,u_segs,v_segs,center:DVec3::ZERO});
    let (outer,inner)=(sphere(3.,72,36),sphere(2.975,56,28));
    println!("difference_us validate_shell convert_shell validate_cones convert_cones intersect output seq shared parallel shared_parallel faces");
    for iter in 0..13 {
        let t=Instant::now();
        let a=boolean_meshes_with(s,BoolOp::Difference,&outer,&inner).unwrap();
        let diff=t.elapsed().as_micros();
        let mut times=[0u128;6];
        let mut expected=vec![];
        for b in &cones {
            let mut t=Instant::now();
            let mut tick=|k:usize|{times[k]+=t.elapsed().as_micros();t=Instant::now()};
            assert!(is_watertight_mesh(&a));tick(0);
            let ma=to_manifold(&a).unwrap();tick(1);
            assert!(is_watertight_mesh(b));tick(2);
            let mb=to_manifold(b).unwrap();tick(3);
            let r=ma.intersection(&mb);assert_eq!(r.status(),MError::NoError);tick(4);
            expected.push(from_manifold(&r,None,35.));tick(5);
        }
        print!("{} ",diff);
        for t in times {print!("{} ",t);}
        let mut measurements=[0;4]; for k in 0..4 { let j=(iter+k)%4; let parallel=j>=2; let shared=j%2==1;
            let t=Instant::now();
            let prep=shared.then(||{assert!(is_watertight_mesh(&a));to_manifold(&a).unwrap()});
            let one=|b:&TriMesh3D|{
                if let Some(ma)=&prep {
                    assert!(is_watertight_mesh(b));
                    let r=ma.intersection(&to_manifold(b).unwrap());
                    assert_eq!(r.status(),MError::NoError);
                    from_manifold(&r,None,35.)
                } else {boolean_meshes_with(s,BoolOp::Intersect,&a,b).unwrap()}
            };
            let got:Vec<_>=if parallel {
                std::thread::scope(|sc|cones.iter().map(|b|sc.spawn(move||one(b))).collect::<Vec<_>>().into_iter().map(|h|h.join().unwrap()).collect())
            } else {cones.iter().map(one).collect()};
            measurements[j] = t.elapsed().as_micros();
            for (m,n) in got.iter().zip(&expected){
                assert_eq!(m.indices.len(),n.indices.len());
                let positions=|m:&TriMesh3D|{
                    let mut v=m.indices.iter().map(|tri|tri.map(|i|m.vertices[i].pos.to_array().map(f64::to_bits))).collect::<Vec<_>>();
                    v.sort_unstable();v
                };
                assert!(positions(m)==positions(n));
            }
        }
        for x in measurements { print!("{} ",x); }
        println!("{}",expected.iter().map(|m|m.indices.len()).sum::<usize>());
    }
}
