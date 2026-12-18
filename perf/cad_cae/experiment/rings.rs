use mathdraw_core::{SphereSpec,build_polyhedron};
use std::time::Instant;
fn ringed(v:&[DVec3], f:&[Vec<usize>], radii:&[f64])->TriMesh3D {
    let n=v.len()-1;
    let mut vs=vec![v[0]];
    for &r in radii {vs.extend(v[1..].iter().map(|&p|p*(r/4.)));}
    let mut fs=f[..n].to_vec();
    for k in 1..radii.len(){
        for side in &f[..n]{
            assert_eq!(side[0],0);
            let (i,j)=(side[1]+n*(k-1),side[2]+n*(k-1));
            fs.push(vec![i,i+n,j+n]);fs.push(vec![i,j+n,j]);
        }
    }
    fs.extend(f[n..].iter().map(|t|t.iter().map(|i|*i+(radii.len()-1)*n).collect()));
    build_polyhedron(&vs,&fs).unwrap()
}
fn boxes(m:&TriMesh3D,edges:bool)->Vec<(DVec3,DVec3)>{
    let (vs,fs,_)=weld_vertices(m);
    let mut result=vec![];
    for [i,j,k] in fs{
        let (a,b,c)=(vs[i],vs[j],vs[k]);
        if !edges{result.push((a.min(b).min(c),a.max(b).max(c)));continue}
        for (x,y) in [(i,j),(j,k),(k,i)]{
            if x<y {result.push((vs[x].min(vs[y]),vs[x].max(vs[y])))}
        }
    }
    result
}
fn count(a:&TriMesh3D,b:&TriMesh3D)->usize{
    let vs=boxes(a,true);let ts=boxes(b,false);
    let mut cnt=0;
    for (lo,hi) in vs {
        for &(mn,mx) in &ts{ cnt+=(lo.cmple(mx).all() && hi.cmpge(mn).all()) as usize; }
    }
    cnt
}
fn main(){
    let mut it=include_str!("in").split_whitespace();
    let radii:&[&[f64]]=&[&[4.],&[0.875,1.125,4.],&[0.75,0.96,1.04,1.25,1.75,4.]];
    let mut sets=vec![vec![];radii.len()];
    for _ in 0..4 {
        let verts=(0..it.next().unwrap().parse::<usize>().unwrap()).map(|_|DVec3::from_array(std::array::from_fn(|_|it.next().unwrap().parse().unwrap()))).collect::<Vec<_>>();
        let faces=(0..it.next().unwrap().parse::<usize>().unwrap()).map(|_|(0..3).map(|_|it.next().unwrap().parse::<usize>().unwrap()).collect::<Vec<_>>()).collect::<Vec<_>>();
        for (set,r) in sets.iter_mut().zip(radii){set.push(ringed(&verts,&faces,r));}
    }
    let s=BoolSpec{solver:GeometrySolver::Manifold,crease_angle_deg:35.};
    let sphere=|radius,u_segs,v_segs|TriMesh3D::sphere(SphereSpec{radius,u_segs,v_segs,center:DVec3::ZERO});
    let a=boolean_meshes_with(s,BoolOp::Difference,&sphere(3.,72,36),&sphere(2.975,56,28)).unwrap();
    for (j,set) in sets.iter().enumerate() {
        let candidates=set.iter().map(|c|count(&a,c)+count(c,&a)).sum::<usize>();
        println!("variant {j} cutter_faces {} candidate_proxy {candidates}",set[0].indices.len());
    }
    for k in 0..10{
        let mut times=[0u128;3];
        for i in 0..3{
            let j=(i+k)%3;
            let t=Instant::now();
            let out=sets[j].iter().map(|b|boolean_meshes_with(s,BoolOp::Intersect,&a,b).unwrap()).collect::<Vec<_>>();
            times[j]=t.elapsed().as_micros();
            if k==0{
                for (n,m) in out.iter().enumerate(){
                    let r=to_manifold(m).unwrap();
                    println!("variant {j} patch {n} faces {} closed {} volume {:.15} area {:.15}",m.indices.len(),is_watertight_mesh(m),r.volume(),r.surface_area());
                }
            }
        }
        println!("us {} {} {}",times[0],times[1],times[2]);
    }
}
