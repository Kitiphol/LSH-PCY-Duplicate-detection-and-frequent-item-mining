# LSH & PCY — Duplicate detection and frequent-item mining

A compact implementation of Locality Sensitive Hashing (LSH) for near-duplicate detection (shingle + MinHash + LSH) and a separate PCY pipeline for frequent itemset mining. The project is written in Rust and includes a fast streaming shingling + MinHash path that avoids constructing a full shingle index.

## Quick summary
- LSH pipeline: cleans email text, shingle (by word), compute MinHash signatures, produce candidate pairs via LSH, and cluster candidates transitively.
- PCY pipeline: transaction grouping, multi-hash bucket counting (PCY) to find frequent size-2 itemsets, then Apriori-like growth for larger itemsets.

Dataset: The Enron Email Dataset from Kaggle. This dataset is a large CSV file (emails.csv) containing over 500,000 emails.


## Prerequisites
- Rust toolchain (stable) and Cargo
- Recommended: run with `--release` for performance

## Quick start — LSH (near-duplicate detection)
1. Place your dataset under `./dataset/`. By default the code reads `./dataset/emails.csv`.
2. Run the LSH pipeline (release build recommended):

```bash
cargo run --release --bin main_lsh
```

Outputs and useful files:
- `./dataset/emails_clean.csv` — cleaned and combined documents used by the pipeline
- (optional) cluster/candidate outputs can be enabled in `src/main.rs` if you want them written to disk (e.g., `clusters.txt`)

Key runtime knobs (edit `src/main.rs`):
- `k` — shingle size (words)
- `num_hashes` — number of MinHash functions
- `bands` — number of LSH bands

Notes:
- The project contains a fast streaming path (`FastShingler::stream_into_minhash_fast`) that builds MinHash signatures without creating a global shingle index. Use the indexed variant only if you need exact shingle sets for later exact Jaccard checks.
- Hashing in this repo is deterministic by default; a random option is available but must be enabled explicitly in `src/shingle_and_min_hash.rs`.

## Quick start — PCY (frequent itemset mining)
Run the PCY binary (transactions dataset expected in `dataset/` — see `src/bin/pcy` for details):

```bash
cargo run --release --bin pcy
```

## Evaluation & benchmarks (notes from experiments)
- A strong parameter configuration found in experiments: `k = 5`, `num_hashes = 150`, `bands = 10`.
- Example metrics observed: Precision ≈ 0.9854, Recall ≈ 0.9294, F1 ≈ 0.9566.
- Runtime: the fast LSH path can process the full email dataset in a few seconds when compiled with `--release` (actual time depends on hardware and dataset size).

Behavioral observations:
- Increasing the number of hash functions tends to raise false negatives (harder to match), while decreasing them increases false positives.
- Changing bands shifts the LSH S-curve: fewer bands -> high precision/low recall (detects only highly-similar pairs); more bands -> higher recall but more false positives.

## Reproducing experiments
1. Build in release mode:

```bash
cargo build --release
```

2. Run the specific binary (examples):

```bash
cargo run --release --bin main_lsh   # LSH pipeline
cargo run --release --bin pcy        # PCY pipeline
```

3. Edit parameters in `src/main.rs` and re-run for different k, number-of-hashes or bands.

## Where to look in the code
- `src/main.rs` — end-to-end LSH pipeline driver and parameter knobs
- `src/shingle_and_min_hash.rs` — shingling and MinHash implementations
- `src/min_hash.rs` — MinHasher utilities
- `src/lsh.rs` and `src/lsh_cluster.rs` — candidate generation and transitive clustering
- `src/bin/pcy/*` — PCY implementation and dataset-specific helpers

## Notes & tips
- Use `--release` for real runs; debug builds are much slower.
- If you need exact Jaccard evaluation, use the indexed shingling path to build exact shingle sets and then compare candidate pairs.

## Author
Kitiphol (repository: de2025t1-a2-Kitiphol)

## License
This repository follows the licensing included with the course distribution. Add or change a LICENSE file if you wish to relicense the code.

---
If you'd like, I can also:
- add example commands showing how to run the LSH pipeline on a smaller subset,
- enable automatic cluster writing to `clusters.txt` in `src/main.rs`, or
- add a short script that runs the main benchmarks and prints a summary.

Please tell me which of those you'd like next.
# LSH & PCY — Duplicate detection and frequent-item mining

A compact implementation of Locality Sensitive Hashing (LSH) for near-duplicate detection (shingle + MinHash + LSH) and a separate PCY pipeline for frequent itemset mining. The project is written in Rust and includes a fast streaming shingling + MinHash path that avoids constructing a full shingle index.

## Quick summary
- LSH pipeline: cleans email text, shingle (by word), compute MinHash signatures, produce candidate pairs via LSH, and cluster candidates transitively.
- PCY pipeline: transaction grouping, multi-hash bucket counting (PCY) to find frequent size-2 itemsets, then Apriori-like growth for larger itemsets.

## Prerequisites
- Rust toolchain (stable) and Cargo
- Recommended: run with `--release` for performance

## Quick start — LSH (near-duplicate detection)
1. Place your dataset under `./dataset/`. By default the code reads `./dataset/emails.csv`.
2. Run the LSH pipeline (release build recommended):

```bash
cargo run --release --bin main_lsh
```

Outputs and useful files:
- `./dataset/emails_clean.csv` — cleaned and combined documents used by the pipeline
- (optional) cluster/candidate outputs can be enabled in `src/main.rs` if you want them written to disk (e.g., `clusters.txt`)

Key runtime knobs (edit `src/main.rs`):
- `k` — shingle size (words)
- `num_hashes` — number of MinHash functions
- `bands` — number of LSH bands

Notes:
- The project contains a fast streaming path (`FastShingler::stream_into_minhash_fast`) that builds MinHash signatures without creating a global shingle index. Use the indexed variant only if you need exact shingle sets for later exact Jaccard checks.
- Hashing in this repo is deterministic by default; a random option is available but must be enabled explicitly in `src/shingle_and_min_hash.rs`.

## Quick start — PCY (frequent itemset mining)
Run the PCY binary (transactions dataset expected in `dataset/` — see `src/bin/pcy` for details):

```bash
cargo run --release --bin pcy
```

## Evaluation & benchmarks (notes from experiments)
- A strong parameter configuration found in experiments: `k = 5`, `num_hashes = 150`, `bands = 10`.
- Example metrics observed: Precision ≈ 0.9854, Recall ≈ 0.9294, F1 ≈ 0.9566.
- Runtime: the fast LSH path can process the full email dataset in a few seconds when compiled with `--release` (actual time depends on hardware and dataset size).

Behavioral observations:
- Increasing the number of hash functions tends to raise false negatives (harder to match), while decreasing them increases false positives.
- Changing bands shifts the LSH S-curve: fewer bands -> high precision/low recall (detects only highly-similar pairs); more bands -> higher recall but more false positives.

## Reproducing experiments
1. Build in release mode:

```bash
cargo build --release
```

2. Run the specific binary (examples):

```bash
cargo run --release --bin main_lsh   # LSH pipeline
cargo run --release --bin pcy        # PCY pipeline
```

3. Edit parameters in `src/main.rs` and re-run for different k, number-of-hashes or bands.

## Where to look in the code
- `src/main.rs` — end-to-end LSH pipeline driver and parameter knobs
- `src/shingle_and_min_hash.rs` — shingling and MinHash implementations
- `src/min_hash.rs` — MinHasher utilities
- `src/lsh.rs` and `src/lsh_cluster.rs` — candidate generation and transitive clustering
- `src/bin/pcy/*` — PCY implementation and dataset-specific helpers

## Notes & tips
- Use `--release` for real runs; debug builds are much slower.
- If you need exact Jaccard evaluation, use the indexed shingling path to build exact shingle sets and then compare candidate pairs.

## Author
Kitiphol (repository: de2025t1-a2-Kitiphol)

## License
This repository follows the licensing included with the course distribution. Add or change a LICENSE file if you wish to relicense the code.

---
If you'd like, I can also:
- add example commands showing how to run the LSH pipeline on a smaller subset,
- enable automatic cluster writing to `clusters.txt` in `src/main.rs`, or
- add a short script that runs the main benchmarks and prints a summary.

Please tell me which of those you'd like next.

# LSH and PCY algorithms 

## How does this work?
### LSH
1) it cleans the input csv filtering all the symbols and numbers out, and then concatenate all the input together 
2) it works by shingle + minhash in one go; thus creating a signature matrix without the need to write an input matrix
3) it then create candidate pairs from those inputs
4) This could be optimized further by stream-lining from shingle to LSH candidate pair generation; but the code will be unreadable. However, I personally find being 0.4 secs faster is neglectable  

* all the hashing functions are deterministic 
* If you want to use the random version, uncomment the code in shingle_and_minhash.rs and comment the other one out 
* It can process 510+k emails in 4.6 - 5.3 secs for candidate pairs and 3.8 - 4.2 secs for clusters
* To run this command: "cargo run --release --bin main_lsh"

### PCY
1) it works by taking an input csv and then group the transaction by member_id and date to get an accurate representation of the transaction
2) it uses multi-hash PCY to create a create set of frequent itemset of size 2
3) it then uses Apriori to create frequent itemset of higher size (k > 2) 
* To run this command: "cargo run --release --bin pcy"



## LSH Benchmark (Task 1.4)

 1. The best parameters: k = 5, number of hash functions = 150, and band = 10

I find that using all these parameters yielded the best results of Precision = 0.9854, Recall Correctness = 0.9294 and F1-Score = 9.566

If number of hash functions increase, it will increase the number of false negative a lot, while decreasing it will increase the False Positives a lot too.

If the number of k and number of hash functions are decreased or increased the precision is is significantly decresased from ~0.94 to 0.4.

2.In experiments, i fixed 𝑚 = 150 and varied the number of bands b = 1, 2, 4, 8, 10, 20, observing how the empirical candidate probabilities changed:

b = 1–2: Only very high-similarity pairs (Jaccard > 0.9) became candidates → very steep S-curve, high precision but low recall.

b = 4–8: The curve shifted left → moderate-similarity pairs (0.7–0.8) started being detected.

b = 10–20/50: The S-curve flattened → higher recall but more false positives.

Overall, the empirical probabilities closely followed the theoretical S-curve trend, confirming that adjusting the number of bands effectively controls the similarity threshold for candidate detection. Small deviations occurred due to finite sample size and hash collisions, but the qualitative pattern matched theory.


3. my best runtime is 3.8 secs for the whole dataset