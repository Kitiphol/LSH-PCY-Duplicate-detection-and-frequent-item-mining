use rand::Rng;
use rayon::prelude::*;
use std::time::Instant;
use std::sync::atomic::{AtomicU64, Ordering};
use std::path::Path;
use std::fs::File;
use std::io::{BufWriter, Write, BufReader, BufRead};

/// MinHasher: one-pass optimized MinHash signature with streaming updates
pub struct MinHasher {
    num_hashes: usize,
    a_coeffs: Vec<u64>,
    b_coeffs: Vec<u64>,
    p: u64,
    num_docs: usize,
    // signature stored as AtomicU64 for safe concurrent updates
    signature: Vec<AtomicU64>,
}

impl MinHasher {
    /// Create a new MinHasher and immediately initialize signature matrix for num_docs.
    /// The signature cells are initialized to u64::MAX and will be updated with fetch_min.
    pub fn new_with_docs(num_hashes: usize, num_docs: usize) -> Self {
        let mut rng = rand::thread_rng();
        let p: u64 = 2305843009213693951; // large prime 2^61 - 1

        let a_coeffs: Vec<u64> = (0..num_hashes)
            .map(|_| rng.gen_range(1..p))
            .collect();

        let b_coeffs: Vec<u64> = (0..num_hashes)
            .map(|_| rng.gen_range(0..p))
            .collect();

        // initialize atomic signature matrix (flattened: num_docs * num_hashes)
        let signature: Vec<AtomicU64> = (0..num_docs * num_hashes)
            .map(|_| AtomicU64::new(u64::MAX))
            .collect();

        Self {
            num_hashes,
            a_coeffs,
            b_coeffs,
            p,
            num_docs,
            signature,
        }
    }

    /// (Compatibility helper) create a MinHasher without signature initialized
    /// If you use this, call init_signature() before update_with_shingle.
    pub fn new(num_hashes: usize) -> Self {
        let mut rng = rand::thread_rng();
        let p: u64 = 2305843009213693951; // large prime 2^61 - 1

        let a_coeffs: Vec<u64> = (0..num_hashes)
            .map(|_| rng.gen_range(1..p))
            .collect();

        let b_coeffs: Vec<u64> = (0..num_hashes)
            .map(|_| rng.gen_range(0..p))
            .collect();

        Self {
            num_hashes,
            a_coeffs,
            b_coeffs,
            p,
            num_docs: 0,
            signature: Vec::new(),
        }
    }

    /// Initialize signature matrix if created with `new`.
    pub fn init_signature(&mut self, num_docs: usize) {
        self.num_docs = num_docs;
        self.signature = (0..num_docs * self.num_hashes)
            .map(|_| AtomicU64::new(u64::MAX))
            .collect();
    }

    /// Streaming update: for a single shingle hash observed in doc_id, update the signature matrix.
    /// This is safe to call concurrently from multiple threads.
    pub fn update_with_shingle(&self, shingle_hash: u64, doc_id: usize) {
        // vectorized loop across hashes
        let base = doc_id * self.num_hashes;
        let p = self.p;
        // compute each hash and atomically fetch_min
        for i in 0..self.num_hashes {
            // (a * x + b) % p
            // use wrapping_mul/wrapping_add to avoid panics on overflow
            let hash_val = (self.a_coeffs[i]
                .wrapping_mul(shingle_hash)
                .wrapping_add(self.b_coeffs[i]))
                % p;
            let idx = base + i;
            // use Relaxed ordering for speed — this is acceptable for MinHash min-aggregation
            self.signature[idx].fetch_min(hash_val, Ordering::Relaxed);
        }
    }

    /// Finalize: collect atomic signature into a plain Vec<u64> (flattened)
    pub fn finalize_signature(&self) -> Vec<u64> {
        self.signature
            .iter()
            .map(|x| x.load(Ordering::Relaxed))
            .collect()
    }

    /// Backwards-compatible compute_signature (kept for reference): If you want to compute from
    /// an existing shingle vector (not used by streaming), here's the older approach.
    #[allow(dead_code)]
    pub fn compute_signature(
        &self,
        shingle_vec: &[(u64, Vec<usize>)],
        num_docs: usize,
    ) -> Vec<u64> {
        let start_total = Instant::now();

        // flattened signature matrix using AtomicU64 for safe concurrent updates
        let signature: Vec<AtomicU64> = (0..num_docs * self.num_hashes)
            .map(|_| AtomicU64::new(u64::MAX))
            .collect();

        // Parallel over shingles
        shingle_vec.par_iter().for_each(|(shingle_hash, doc_ids)| {
            for &doc_id in doc_ids {
                for i in 0..self.num_hashes {
                    let hash_val = (self.a_coeffs[i]
                        .wrapping_mul(*shingle_hash)
                        .wrapping_add(self.b_coeffs[i]))
                        % self.p;

                    let idx = doc_id * self.num_hashes + i;
                    signature[idx].fetch_min(hash_val, Ordering::Relaxed);
                }
            }
        });

        // Convert AtomicU64 back to plain Vec<u64>
        let result: Vec<u64> = signature.iter().map(|x| x.load(Ordering::Relaxed)).collect();

        println!(
            "🏁 MinHash (atomic, one-pass) signature generated in {:.2?}",
            start_total.elapsed()
        );
        result
    }
}

/// write signature (flattened rows) to CSV
pub fn write_signature_to_file<P: AsRef<Path>>(
    signature: &[u64],
    num_docs: usize,
    num_hashes: usize,
    path: P,
) -> std::io::Result<()> {
    let file = File::create(path)?;
    let mut writer = BufWriter::new(file);

    for doc_id in 0..num_docs {
        let row_start = doc_id * num_hashes;
        let row_end = row_start + num_hashes;
        let row = &signature[row_start..row_end];

        // join hash values with commas
        let line = row.iter()
            .map(|v| v.to_string())
            .collect::<Vec<_>>()
            .join(",");

        writeln!(writer, "{}", line)?;
    }

    writer.flush()?;
    Ok(())
}

/// rudimentary CSV checker (keeps previous behavior)
pub fn check_csv_shape(path: &str) -> std::io::Result<()> {
    let file = File::open(path)?;
    let reader = BufReader::new(file);

    let mut num_rows = 0;
    let mut num_cols = 0;
    let mut warnings = 0;

    for line in reader.lines() {
        let line = line?;
        num_rows += 1;

        let cols: Vec<&str> = line.split(',').collect();
        if num_cols == 0 {
            num_cols = cols.len();
        } else if cols.len() != num_cols {
            eprintln!(
                "⚠️ Warning: Row {} has {} columns, expected {}",
                num_rows, cols.len(), num_cols
            );
            warnings += 1;
        }

        for (i, val) in cols.iter().enumerate() {
            match val.parse::<u64>() {
                Ok(v) => {
                    if v == u64::MAX {
                        eprintln!(
                            "⚠️ Warning: Row {}, column {} has MAX value (missing shingle?)",
                            num_rows, i
                        );
                        warnings += 1;
                    }
                }
                Err(_) => {
                    eprintln!(
                        "⚠️ Warning: Row {}, column {} has invalid value '{}'",
                        num_rows, i, val
                    );
                    warnings += 1;
                }
            }
        }
    }

    println!("CSV shape: {} rows x {} columns", num_rows, num_cols);
    if warnings > 0 {
        println!("⚠️ Total warnings detected: {}", warnings);
    } else {
        println!("✅ No warnings detected in CSV");
    }

    Ok(())
}
