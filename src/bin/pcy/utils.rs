pub fn bitmap_from_buckets(bucket_counts: &[u32], threshold: usize) -> Vec<bool> {
    bucket_counts.iter().map(|&c| c as usize >= threshold).collect()
}
