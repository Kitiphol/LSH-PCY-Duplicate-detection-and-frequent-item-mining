use rayon::prelude::*;
use crate::lsh::fast_band_hash;


/// Simple Union-Find (Disjoint Set Union)
#[derive(Debug)]
struct UnionFind {
    parent: Vec<usize>,
    rank: Vec<u8>,
}

impl UnionFind {
    fn new(n: usize) -> Self {
        Self {
            parent: (0..n).collect(),
            rank: vec![0; n],
        }
    }

    fn find(&mut self, x: usize) -> usize {
        if self.parent[x] != x {
            let root = self.find(self.parent[x]);
            self.parent[x] = root;
        }
        self.parent[x]
    }

    fn union(&mut self, a: usize, b: usize) {
        let mut ra = self.find(a);
        let mut rb = self.find(b);
        if ra == rb {
            return;
        }
        if self.rank[ra] < self.rank[rb] {
            std::mem::swap(&mut ra, &mut rb);
        }
        self.parent[rb] = ra;
        if self.rank[ra] == self.rank[rb] {
            self.rank[ra] += 1;
        }
    }

    fn groups(&mut self) -> Vec<Vec<usize>> {
        // Build clusters in a Vec<Vec<usize>>
        let mut roots = vec![Vec::new(); self.parent.len()];
        for i in 0..self.parent.len() {
            let root = self.find(i);
            roots[root].push(i);
        }
        roots.into_iter().filter(|g| g.len() > 1).collect()
    }
}






pub fn lsh_clusters_transitive_sorted(
    signature: &[u64],
    num_docs: usize,
    num_hashes: usize,
    bands: usize,
) -> Result<Vec<Vec<usize>>, String> {
    if num_hashes % bands != 0 {
        return Err("num_hashes must be divisible by bands".to_string());
    }
    let rows_per_band = num_hashes / bands;

    // STEP 1: Parallel map over bands
    //
    // For each band we compute all unions needed for that band
    //
    let all_unions: Vec<(usize, usize)> = (0..bands)
        .into_par_iter()
        .flat_map(|band| {
            let mut pairs: Vec<(u64, usize)> = Vec::with_capacity(num_docs);

            // Compute (hash, doc)
            for doc in 0..num_docs {
                let start = doc * num_hashes + band * rows_per_band;
                let end = start + rows_per_band;
                let h = fast_band_hash(&signature[start..end]);
                pairs.push((h, doc));
            }

            // Sort by hash
            pairs.sort_unstable_by_key(|p| p.0);

            // Collect union pairs
            let mut unions = Vec::<(usize, usize)>::new();

            let mut i = 0;
            while i < pairs.len() {
                let mut j = i + 1;
                while j < pairs.len() && pairs[j].0 == pairs[i].0 {
                    j += 1;
                }

                if j - i > 1 {
                    let first = pairs[i].1;
                    for k in i + 1..j {
                        unions.push((first, pairs[k].1));
                    }
                }
                i = j;
            }

            unions
        })
        .collect(); // collected from all bands

    // STEP 2: Apply unions sequentially (safe)
    let mut uf = UnionFind::new(num_docs);
    for (a, b) in all_unions {
        uf.union(a, b);
    }

    Ok(uf.groups())
}

