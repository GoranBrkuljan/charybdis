//! Renders the chart and the table of a `results.json` again, next to it, without running the
//! benchmark:
//!
//! ```sh
//! cargo run -p charybdis_bench --bin render -- target/tmp/charybdis-bench/results.json
//! ```

use std::error::Error;
use std::path::Path;

use charybdis_bench::report::{self, Results};

fn main() -> Result<(), Box<dyn Error>> {
    let path = std::env::args().nth(1).ok_or("usage: render <results.json>")?;
    let path = Path::new(&path);
    let dir = path.parent().ok_or("the results file has no directory")?;
    let results: Results = serde_json::from_str(&std::fs::read_to_string(path)?)?;

    std::fs::write(dir.join("benchmarks.svg"), report::svg(&results))?;
    std::fs::write(dir.join("results.md"), report::markdown_table(&results))?;
    println!(
        "Rendered {} and {}",
        dir.join("benchmarks.svg").display(),
        dir.join("results.md").display()
    );

    Ok(())
}
