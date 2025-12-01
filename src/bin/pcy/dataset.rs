use csv::ReaderBuilder;
use std::collections::{HashMap, HashSet};
use std::io;

pub struct BasketDataset;

impl BasketDataset {
    /// Load CSV with columns: Member_number, Date, itemDescription
    /// Groups by (Member_number, Date) to form one basket per day per member.
    pub fn load_from_csv(path: &str) -> io::Result<Vec<Vec<String>>> {
        let mut rdr = ReaderBuilder::new()
            .has_headers(true)
            .from_path(path)?;

        // group by (member, date)
        let mut baskets: HashMap<(String, String), HashSet<String>> = HashMap::new();

        for result in rdr.records() {
            let record = result?;
            let member = record.get(0).unwrap_or("").trim().to_string();
            let date = record.get(1).unwrap_or("").trim().to_string();
            let item = record.get(2).unwrap_or("").trim().to_lowercase();

            if !member.is_empty() && !date.is_empty() && !item.is_empty() {
                baskets
                    .entry((member.clone(), date.clone()))
                    .or_default()
                    .insert(item);
            }
        }

        // Convert to Vec<Vec<String>>
        Ok(baskets
            .into_values()
            .map(|s| {
                let mut v: Vec<String> = s.into_iter().collect();
                v.sort(); // deterministic order
                v
            })
            .collect())
    }
}
