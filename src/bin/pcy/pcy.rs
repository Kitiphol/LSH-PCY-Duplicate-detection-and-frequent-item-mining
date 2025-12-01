use crate::hashing::hash_pair;
use crate::dataset::BasketDataset;
use itertools::Itertools;
use rayon::prelude::*;
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

#[derive(Debug, Clone)]
pub struct PCYConfig {
    pub support_threshold: f64,
    pub table_size: usize,
    pub max_k: usize,
    pub multihash: bool,
    pub n_hashes: usize,
    pub confidence_threshold: f64,
}

#[derive(Debug)]
pub struct PCY {
    pub config: PCYConfig,
    pub baskets: Vec<Vec<String>>,
}

impl PCY {
    pub fn new(config: PCYConfig) -> Self {
        Self {
            config,
            baskets: Vec::new(),
        }
    }

    /// Load CSV into baskets (uses your BasketDataset)
    pub fn load_csv(&mut self, path: &str) -> std::io::Result<()> {
        self.baskets = BasketDataset::load_from_csv(path)?;
        println!("Loaded {} baskets.", self.baskets.len());
        Ok(())
    }

    // ======== PCY Pass 1 & Pass 2 ========

    fn pass1(&self) -> (HashMap<String, usize>, Vec<Vec<u32>>) {
        let mut item_counts: HashMap<String, usize> = HashMap::new();
        let n_hashes = if self.config.multihash {
            self.config.n_hashes.max(1)
        } else {
            1
        };
        let mut buckets_per_hash: Vec<Vec<u32>> =
            vec![vec![0u32; self.config.table_size]; n_hashes];

        let base_seed = 0xDEADBEEF_u64;

        for basket in &self.baskets {
            let mut seen_local: HashSet<&String> = HashSet::new();
            let unique: Vec<&String> = basket.iter().filter(|it| seen_local.insert(it)).collect();

            for &it in &unique {
                *item_counts.entry(it.clone()).or_insert(0) += 1;
            }

            for i in 0..unique.len() {
                for j in (i + 1)..unique.len() {
                    let (a, b) = (unique[i], unique[j]);
                    for h in 0..n_hashes {
                        let seed =
                            base_seed.wrapping_add((h as u64).wrapping_mul(0x9E3779B97F4A7C15));
                        let idx = hash_pair(a, b, seed, self.config.table_size);
                        buckets_per_hash[h][idx] = buckets_per_hash[h][idx].saturating_add(1);
                    }
                }
            }
        }

        (item_counts, buckets_per_hash)
    }

    fn pass2(
        &self,
        freq_items: &HashSet<String>,
        bitmaps: &Vec<Vec<bool>>,
        threshold: usize,
    ) -> HashMap<(String, String), usize> {
        let mut pair_counts: HashMap<(String, String), usize> = HashMap::new();
        let base_seed = 0xDEADBEEF_u64;
        let n_hashes = bitmaps.len().max(1);

        for basket in &self.baskets {
            let mut seen_local: HashSet<&String> = HashSet::new();
            let items: Vec<&String> = basket
                .iter()
                .filter(|item| freq_items.contains(*item) && seen_local.insert(item))
                .collect();

            for i in 0..items.len() {
                for j in (i + 1)..items.len() {
                    let (a, b) = (items[i], items[j]);
                    let mut candidate = false;
                    for h in 0..n_hashes {
                        let seed =
                            base_seed.wrapping_add((h as u64).wrapping_mul(0x9E3779B97F4A7C15));
                        let idx = hash_pair(a, b, seed, self.config.table_size);
                        if bitmaps[h][idx] {
                            candidate = true;
                            break;
                        }
                    }

                    if candidate {
                        let mut pair = (a.clone(), b.clone());
                        if pair.0 > pair.1 {
                            std::mem::swap(&mut pair.0, &mut pair.1);
                        }
                        *pair_counts.entry(pair).or_insert(0) += 1;
                    }
                }
            }
        }

        pair_counts
            .into_iter()
            .filter(|(_, c)| *c >= threshold)
            .collect()
    }

    // ======== Apriori helpers ========

    fn generate_candidates_from_prev(prev_freq: &HashSet<Vec<String>>, k: usize) -> HashSet<Vec<String>> {
        let mut candidates: HashSet<Vec<String>> = HashSet::new();
        let mut prev_list: Vec<&Vec<String>> = prev_freq.iter().collect();
        prev_list.sort();

        for i in 0..prev_list.len() {
            for j in (i + 1)..prev_list.len() {
                let a = prev_list[i];
                let b = prev_list[j];
                if a[..k - 2] == b[..k - 2] {
                    let mut cand = a.clone();
                    cand.push(b[k - 2].clone());
                    cand.sort();
                    candidates.insert(cand);
                }
            }
        }

        candidates
    }

    fn prune_candidates(cands: &HashSet<Vec<String>>, prev_freq: &HashSet<Vec<String>>, k: usize) -> HashSet<Vec<String>> {
        cands
            .par_iter()
            .filter_map(|cand| {
                let all_subsets_present = (0..k).all(|rem_idx| {
                    let subset: Vec<String> = cand
                        .iter()
                        .enumerate()
                        .filter(|(idx, _)| *idx != rem_idx)
                        .map(|(_, v)| v.clone())
                        .collect();
                    prev_freq.contains(&subset)
                });
                if all_subsets_present {
                    Some(cand.clone())
                } else {
                    None
                }
            })
            .collect()
    }

    fn count_candidates(
        &self,
        candidates: &HashSet<Vec<String>>,
        k: usize,
        freq_items_l1: &HashSet<String>,
    ) -> HashMap<Vec<String>, usize> {
        let mut counts: HashMap<Vec<String>, usize> = HashMap::new();

        if candidates.is_empty() {
            return counts;
        }

        for basket in &self.baskets {
            let mut seen_local: HashSet<&String> = HashSet::new();
            let items: Vec<&String> = basket
                .iter()
                .filter(|it| freq_items_l1.contains(*it) && seen_local.insert(it))
                .collect();

            if items.len() < k {
                continue;
            }

            for comb in items.iter().combinations(k) {
                let mut key: Vec<String> = comb.into_iter().map(|s| (*s).clone()).collect();
                key.sort();
                if candidates.contains(&key) {
                    *counts.entry(key).or_insert(0) += 1;
                }
            }
        }

        counts
    }

    // ======== Association Rule Generation ========

    pub fn generate_association_rules_parallel(
        &self,
        freq_sets: &HashMap<Vec<String>, usize>,
        conf_threshold: f64,
    ) {
        let mut support_map: HashMap<Vec<String>, usize> = HashMap::with_capacity(freq_sets.len());
        for (set, &count) in freq_sets.iter() {
            let mut sorted = set.clone();
            sorted.sort();
            support_map.insert(sorted, count);
        }
        let support_map = Arc::new(support_map);

        let rules: Vec<(Vec<String>, Vec<String>, f64, usize)> = freq_sets
            .par_iter()
            .filter_map(|(itemset, &sup_i)| {
                if itemset.len() < 2 {
                    return None;
                }

                let item_local = itemset.clone();
                let support_map = Arc::clone(&support_map);

                let mut rhs_list: Vec<Vec<String>> = item_local.iter().cloned().combinations(1).collect();
                let mut collected_rules: Vec<(Vec<String>, Vec<String>, f64, usize)> = Vec::new();

                while !rhs_list.is_empty() {
                    let mut valid_rhs: Vec<Vec<String>> = Vec::new();

                    for rhs in rhs_list.iter() {
                        let lhs: Vec<String> = item_local
                            .iter()
                            .filter(|x| !rhs.contains(x))
                            .cloned()
                            .collect();

                        let mut lhs_sorted = lhs.clone();
                        lhs_sorted.sort();

                        if let Some(&sup_lhs) = support_map.get(&lhs_sorted) {
                            let conf = sup_i as f64 / sup_lhs as f64;
                            if conf >= conf_threshold {
                                collected_rules.push((lhs_sorted.clone(), rhs.clone(), conf, sup_i));
                                valid_rhs.push(rhs.clone());
                            }
                        }
                    }

                    if valid_rhs.is_empty() {
                        break;
                    }

                    let k_rhs = valid_rhs[0].len();
                    let mut next_set: HashSet<Vec<String>> = HashSet::new();
                    for i in 0..valid_rhs.len() {
                        for j in (i + 1)..valid_rhs.len() {
                            let a = &valid_rhs[i];
                            let b = &valid_rhs[j];
                            if k_rhs >= 1 && a[..k_rhs - 1] == b[..k_rhs - 1] {
                                let mut merged = a.clone();
                                merged.push(b[k_rhs - 1].clone());
                                merged.sort();
                                next_set.insert(merged);
                            }
                        }
                    }

                    rhs_list = next_set.into_iter().collect();
                }

                Some(collected_rules)
            })
            .flatten()
            .collect();

        let mut rules_sorted = rules;
        rules_sorted.sort_by(|a, b| b.2.partial_cmp(&a.2).unwrap());

        println!(
            "\n=== Top 10 Association Rules (conf ≥ {:.2}) ===",
            conf_threshold
        );
        for (lhs, rhs, conf, sup) in rules_sorted.iter().take(10) {
            println!("  {:?} => {:?} | conf = {:.3}, support = {}", lhs, rhs, conf, sup);
        }
        println!("  ... total {} rules found", rules_sorted.len());
    }

    // ======== Main runner ========

    pub fn run(&self) {
        let n_trans = self.baskets.len();
        let threshold = (self.config.support_threshold * n_trans as f64).ceil() as usize;

        println!(
            "\nRunning PCY with support={} ({} baskets), n_hashes={}",
            threshold, n_trans, self.config.n_hashes
        );

        let (item_counts, buckets_per_hash) = self.pass1();

        let freq_items_l1: HashSet<String> = item_counts
            .iter()
            .filter_map(|(k, &v)| if v >= threshold { Some(k.clone()) } else { None })
            .collect();

        println!("Pass 1 done: {} frequent items found", freq_items_l1.len());

        // ✅ FIX: include 1-itemsets in all_freq_sets for support lookup
        let mut all_freq_sets: HashMap<Vec<String>, usize> = HashMap::new();
        for item in &freq_items_l1 {
            let count = item_counts[item];
            all_freq_sets.insert(vec![item.clone()], count);
        }

        let bitmaps: Vec<Vec<bool>> = buckets_per_hash
            .iter()
            .map(|buckets| buckets.iter().map(|&cnt| (cnt as usize) >= threshold).collect())
            .collect();

        let freq_pairs_map = self.pass2(&freq_items_l1, &bitmaps, threshold);
        println!("Pass 2 done: {} frequent pairs found", freq_pairs_map.len());

        for ((a, b), &c) in &freq_pairs_map {
            let mut v = vec![a.clone(), b.clone()];
            v.sort();
            all_freq_sets.insert(v, c);
        }

        let mut prev_freq_set: HashSet<Vec<String>> = all_freq_sets
            .keys()
            .filter(|k| k.len() == 2)
            .cloned()
            .collect();
        let mut k = 3usize;

        while k <= self.config.max_k && !prev_freq_set.is_empty() {
            println!("\n--- Generating candidates for k = {} ---", k);
            let raw_candidates = PCY::generate_candidates_from_prev(&prev_freq_set, k);
            let candidates = PCY::prune_candidates(&raw_candidates, &prev_freq_set, k);
            if candidates.is_empty() {
                break;
            }
            let counts = self.count_candidates(&candidates, k, &freq_items_l1);
            let freq_k: HashMap<Vec<String>, usize> = counts
                .into_iter()
                .filter(|(_, c)| *c >= threshold)
                .collect();

            println!("  Found {} frequent {}-itemsets", freq_k.len(), k);
            if freq_k.is_empty() {
                break;
            }

            all_freq_sets.extend(freq_k.clone());
            prev_freq_set = freq_k.keys().cloned().collect();
            k += 1;
        }

        println!(
            "\n✅ Done mining frequent itemsets (max k = {}). Found total {} itemsets.",
            k - 1,
            all_freq_sets.len()
        );

        // Print largest sets
        if !all_freq_sets.is_empty() {
            let max_k = all_freq_sets.keys().map(|set| set.len()).max().unwrap_or(1);
            let mut largest_sets: Vec<(&Vec<String>, &usize)> = all_freq_sets
                .iter()
                .filter(|(set, _)| set.len() == max_k)
                .collect();

            largest_sets.sort_by(|a, b| b.1.cmp(a.1));

            println!("\n=== Largest Frequent Itemsets (size = {}) ===", max_k);
            for (set, count) in &largest_sets {
                println!("  {:?}  | count = {}", set, count);
            }
            println!("  ... total {} largest sets found", largest_sets.len());
        } else {
            println!("No frequent itemsets found.");
        }
        println!("============================================\n");

        // Generate association rules (now includes {milk}→{soda}, etc.)
        self.generate_association_rules_parallel(&all_freq_sets, self.config.confidence_threshold);
    }
}
