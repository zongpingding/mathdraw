fn face_test(group: &[usize], slots: &mut [Option<ProjectedMesh2D>], indexes: &[Index]) -> Vec<ProjectedMesh2D> {
    let mut faces = Vec::new();
    let mut owners = Vec::new();
    for &i in group {
        for face in &indexes[i].faces {
            owners.push(i);
            faces.push(*face);
        }
    }
    let n = faces.len();
    let index = Index::new(faces);
    let mut adj = vec![Vec::new(); n];
    let mut poly = Vec::new();
    let mut ids = Vec::new();
    let mut cross = 0;
    let mut mixed = 0;
    for (i, a) in index.faces.iter().enumerate() {
        index.candidates(a, &mut ids);
        for &j in ids.iter().filter(|&&j| j > i) {
            let Some(delta) = a.overlap(&index.faces[j], &mut poly) else {continue};
            let eps = WorldTolerance::depth_order_eps(a.z.abs().max_element());
            let behind = poly.iter().any(|w| w.dot(delta) > eps);
            let ahead = poly.iter().any(|w| w.dot(delta) < -eps);
            if behind {adj[i].push(j);}
            if ahead {adj[j].push(i);}
            if behind && ahead {cross+=1; mixed+=usize::from(owners[i]!=owners[j]);}
        }
    }
    let scc = tarjan_scc(n, &adj);
    let mut rank = vec![0usize; n];
    let mut conflicts = 0;
    let mut largest = 0;
    for comp in &scc {
        if comp.len() > 1 { conflicts+=comp.len(); largest=largest.max(comp.len()); }
        let r = comp.iter().flat_map(|&i| &adj[i]).map(|&j| rank[j]+1).max().unwrap_or(0);
        for &i in comp { rank[i]=r; }
    }
    eprintln!("trial group={group:?} n={n} conflicts={conflicts} largest={largest} cross={cross} mixed={mixed} ranks={:?}",rank.iter().max());
    let mut offset = 0;
    let mut layers = Vec::new();
    for &i in group {
        let mut mesh = slots[i].take().unwrap();
        let mut buckets = BTreeMap::<usize,Vec<ProjectedTri2D>>::new();
        for tri in mesh.front_tris.drain(..).chain(mesh.back_tris.drain(..)) {
            buckets.entry(rank[offset]).or_default().push(tri);
            offset+=1;
        }
        for (r,tris) in buckets {
            let mut m = mesh.clone();
            (m.front_tris, m.back_tris) = tris.into_iter().partition(|t|t.front_facing);
            layers.push((std::cmp::Reverse(r),m));
        }
    }
    layers.sort_by_key(|x|x.0);
    layers.into_iter().map(|x|x.1).collect()
}
