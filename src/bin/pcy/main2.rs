mod dataset;
mod hashing;
mod pcy;
mod utils;

use crate::pcy::{PCY, PCYConfig};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    // Configure PCY
    let config = PCYConfig {
        support_threshold: 0.001, 
        confidence_threshold: 0.1, 
        table_size: 65535,     
        max_k: 5,
        multihash: true,
        n_hashes: 100,            
    };

    let mut pcy = PCY::new(config);

    // Load CSV (grouped by Member_number)
    pcy.load_csv("./dataset/Groceries_dataset.csv")?;

    // Run the PCY algorithm
    pcy.run();

    Ok(())
}
