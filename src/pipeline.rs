use polars::prelude::*;
use std::fs::File;
use std::io::BufWriter;
use std::time::Instant;
use std::borrow::Cow;

pub fn read_csv(file_path: &str, select_columns: Option<Vec<String>>) -> PolarsResult<DataFrame> {
    let select_columns_arc = select_columns.map(|cols| {
        let small_strs: Vec<PlSmallStr> = cols.into_iter().map(PlSmallStr::from).collect();
        Arc::from(small_strs.into_boxed_slice())
    });

    let reader = CsvReadOptions::default()
        .with_has_header(true)
        .with_columns(select_columns_arc)
        .try_into_reader_with_file_path(Some(file_path.into()))?;

    let df = reader.finish()?;

    println!(
        "✅ Loaded {} rows and {} columns from {}",
        df.height(),
        df.width(),
        file_path
    );

    Ok(df)
}




pub fn extract_headers_body(df: &DataFrame) -> PolarsResult<DataFrame> {
    let lazy_df = df.clone().lazy();

    let df_cleaned = lazy_df
        .select([
            // Extract From
            col("message")
                .str()
                .extract(lit(r"(?i)From:\s*(.+)"), 1)
                .alias("from"),

            // Combine To + Cc
            (
                col("message")
                    .str()
                    .extract(lit(r"(?im)^To:[ \t]*([^\r\n]*)"), 1)
                    .fill_null(lit(""))
                    + lit(" ")
                    + col("message")
                        .str()
                        .extract(lit(r"(?im)^Cc:[ \t]*([^\r\n]*)"), 1)
                        .fill_null(lit(""))
            )
            .str()
            .replace_all(lit(r"\s+"), lit(" "), false)
            .str()
            .strip_chars(lit(" \t\r\n"))
            .alias("to"),

            // Extract Subject
            col("message")
                .str()
                .extract(lit(r"(?im)^Subject:[ \t]*([^\r\n]*)"), 1)
                .str()
                .replace_all(lit(r"^\s*$"), lit(""), false)
                .fill_null(lit(""))
                .alias("subject"),

            // Extract body
            col("message")
                .str()
                .replace(lit(r"(?is)^.*?\r?\n\r?\n"), lit(""), false)
                .alias("body"),
        ])
        .collect()?; // executes the lazy frame and returns new df

    println!(
        "✅ Extracted headers and body ({} rows)",
        df_cleaned.height()
    );

    Ok(df_cleaned)
}



pub fn combine_and_clean(df: &DataFrame) -> PolarsResult<DataFrame> {
    println!("⚡ Combining and cleaning text...");

    let concat_expr = col("from")
        .fill_null(lit(""))
        .cast(DataType::String)
        + lit(" ")
        + col("to").fill_null(lit("")).cast(DataType::String)
        + lit(" ")
        + col("subject").fill_null(lit("")).cast(DataType::String)
        + lit(" ")
        + col("body").fill_null(lit("")).cast(DataType::String);

    let cleaned_expr = concat_expr
        .str()
        .to_lowercase()
        .str()

        // ✅ remove domains but keep usernames
        .replace_all(lit(r"@[\w\.-]+"), lit(""), false)
        .str()

        // ✅ remove quoted replies and forwarded message lines
        .replace_all(lit(r"(?m)^>.*$"), lit(" "), false)
        .str()
        .replace_all(lit(r"(?im)^forwarded by.*$"), lit(" "), false)
        .str()
        .replace_all(lit(r"(?im)^-----original message-----"), lit(" "), false)

        // ✅ remove boilerplate and metadata
        .str()
        .replace_all(
            lit(r"(?im)(x\-from:|x\-to:|x\-cc:|x\-bcc:|x\-folder:|x\-origin:|x\-filename:|content\-type:|mime\-version:|message\-id:|sent by|regards|cheers|sincerely)"),
            lit(" "),
            false
        )

        // ✅ remove digits and non-letters
        .str()
        .replace_all(lit(r"[^a-z\s]"), lit(" "), false)
        .str()

        // ✅ collapse multiple spaces/newlines
        .replace_all(lit(r"\s+"), lit(" "), false)
        .str()

        // ✅ trim whitespace
        .strip_chars(lit(" \t\r\n"))
        .alias("cleaned");

    let out = df
        .clone()
        .lazy()
        .with_columns([cleaned_expr])
        .collect()?;

    println!("✅ Combined and cleaned text for {} rows", out.height());
    Ok(out)
}









pub fn drop_short_docs_inplace(df: &mut DataFrame, k: usize) -> PolarsResult<()> {
    // Get the "cleaned" column
    let cleaned_col = df.column("cleaned")?.str()?;

    // Create a boolean mask of which rows to keep
    let mask = cleaned_col
        .into_iter()
        .map(|opt_text| opt_text.map(|t| t.split_whitespace().count() >= k).unwrap_or(false))
        .collect::<BooleanChunked>();

    // Compute the inverse mask for rows that will be dropped
    let drop_mask = mask
        .into_iter()
        .map(|v| Some(!v.unwrap_or(false)))
        .collect::<BooleanChunked>();

    // Get the dropped rows
    let dropped = df.filter(&drop_mask)?;



    // Print the dropped rows (or just their "cleaned" text)
    // println!("Dropping {} short docs (word count < {}):", dropped.height(), k);
    // if dropped.height() > 0 {
    //     if let Ok(col) = dropped.column("cleaned") {
    //         for opt_text in col.str()?.into_iter() {
    //             if let Some(t) = opt_text {
    //                 println!("  → {}", t);
    //             }
    //         }
    //     }
    // }




    

    // Filter the dataframe in place
    let filtered = df.filter(&mask)?;
    *df = filtered;

    Ok(())
}







pub fn write_cleaned_to_csv(mut df: DataFrame, path: &str) -> PolarsResult<()> {
    // Ensure cleaned column has no newlines/tabs and report
    df = enforce_single_line_and_report(df)?;

    //use vec!["from", "to", "subject", "cleaned"]; in case you want to see more 
    let cols_to_write = vec!["cleaned"]
        .into_iter()
        .map(|s| s.to_string())
        .collect::<Vec<String>>();

    let mut df_to_write = df.select(&cols_to_write)?;

    // write to CSV
    let start = Instant::now();
    let file = File::create(path)?;
    let mut writer = CsvWriter::new(BufWriter::new(file));
    writer.finish(&mut df_to_write)?;
    println!("✅ Wrote {} rows to {} in {:.2?}", df_to_write.height(), path, start.elapsed());
    Ok(())
}











/// Ensure `cleaned` has no newline-like chars and report count/sample
pub fn enforce_single_line_and_report(mut df: DataFrame) -> PolarsResult<DataFrame> {
    // Final pass: replace any stray newline/tab/carriage returns in cleaned
    let cleaned = df
        .column("cleaned")?
        .str()?
        .apply(|opt_s| {
            opt_s.map(|s| {
                Cow::Owned(
                    s.replace('\n', " ")
                     .replace('\r', " ")
                     .replace('\t', " ")
                     .trim()
                     .to_string()
                )
            })
        })
        .into_series();
    df.replace("cleaned", cleaned)?;

    // Diagnostics: how many cleaned rows still contain newline chars (should be 0)
    let has_newline = df
        .column("cleaned")?
        .str()?
        .into_iter()
        .map(|opt| {
            opt.map(|s| s.contains('\n') || s.contains('\r') || s.contains('\t'))
                .unwrap_or(false)
        })
        .collect::<BooleanChunked>();
    let count_bad = has_newline.sum().unwrap_or(0);
    println!("🔎 Rows in `cleaned` still containing newline/tab: {}", count_bad);

    if count_bad > 0 {
        // print up to 5 offending samples for debugging
        let mut shown = 0;
        for opt in df.column("cleaned")?.str()?.into_iter() {
            if let Some(s) = opt {
                if (s.contains('\n') || s.contains('\r') || s.contains('\t')) && shown < 5 {
                    println!("❗ Offending `cleaned` sample: {:?}", s);
                    shown += 1;
                }
            }
            if shown >= 5 { break; }
        }
    }

    Ok(df)
}
