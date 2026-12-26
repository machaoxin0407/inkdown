//! Usage: cargo run --release -p inkdown-core --example index_benchmark -- [notes-fixture]
use anyhow::{Result, ensure};
use inkdown_core::search::Index;
use std::{collections::HashMap, fs, path::PathBuf, time::Instant};
fn main() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let source = if let Some(p) = std::env::args_os().nth(1) {
        PathBuf::from(p)
    } else {
        let source = tmp.path().join("notes");
        fs::create_dir(&source)?;
        for n in 0..10000 {
            let word = if n % 500 == 0 {
                "目标词"
            } else {
                "样例内容"
            };
            fs::write(
                source.join(format!("{n}.md")),
                format!("# Note {n}\n\n{word}"),
            )?;
        }
        source
    };
    let ms = |start: Instant| start.elapsed().as_secs_f64() * 1000.;
    let start = Instant::now();
    let mut index = Index::open(tmp.path(), &source)?;
    ensure!(index.scan(|| false)? == 10000, "incorrect fixture");
    let mut report = serde_json::json!({"index_ms":ms(start)});
    for (query, expected) in [("目标词", 20), ("无此单词", 0), ("目标", 20)] {
        let mut v = vec![];
        for _ in 0..5 {
            let start = Instant::now();
            let hits = index.search(query, false, &HashMap::new(), || false)?;
            v.push(ms(start));
            ensure!(
                hits.hits.len() == expected
                    && !hits.cancelled
                    && !hits.truncated
                    && hits.skipped == 0
            );
        }
        let mut ordered = v.clone();
        ordered.sort_by(f64::total_cmp);
        report[query] = serde_json::json!({"hits":expected,"median_ms":ordered[2],"samples":v});
    }
    println!("{}", serde_json::to_string_pretty(&report)?);
    Ok(())
}
