//! Charybdis compared with the ScyllaDB driver used directly, in every scenario that Charybdis
//! supports. See `charybdis-bench/README.md` for how to run it.

use std::path::PathBuf;

use charybdis_bench::harness::{self, Comparison, Settings};
use charybdis_bench::report::{self, Environment, Results, ScenarioResult};
use charybdis_bench::scenarios::Scenario;
use charybdis_bench::setup::{BenchError, Ctx, KEYSPACE};
use chrono::Utc;

const DEFAULT_NODE: &str = "127.0.0.1:9042";

fn main() -> Result<(), BenchError> {
    // `cargo bench` passes `--bench`; any other argument selects the scenarios whose id contains it
    let filters = std::env::args()
        .skip(1)
        .filter(|arg| !arg.starts_with('-'))
        .collect::<Vec<String>>();
    let scenarios = Scenario::ALL
        .into_iter()
        .filter(|scenario| filters.is_empty() || filters.iter().any(|filter| scenario.id().contains(filter.as_str())))
        .collect::<Vec<Scenario>>();

    if scenarios.is_empty() {
        return Err(format!("no scenario matches {filters:?}").into());
    }

    let node = std::env::var("SCYLLA_URI").unwrap_or_else(|_| DEFAULT_NODE.to_string());
    let settings = Settings::from_env()?;
    let out_dir = std::env::var_os("CHARYBDIS_BENCH_OUT")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("charybdis-bench"));

    let runtime = tokio::runtime::Runtime::new()?;
    let results = runtime.block_on(run(&node, &scenarios, &settings))?;

    print!("{}", report::console_table(&results));

    std::fs::create_dir_all(&out_dir)?;
    std::fs::write(out_dir.join("results.json"), serde_json::to_string_pretty(&results)?)?;
    std::fs::write(out_dir.join("results.md"), report::markdown_table(&results))?;
    std::fs::write(out_dir.join("benchmarks.svg"), report::svg(&results))?;
    // cargo runs a benchmark in the directory of its package, which a relative path starts from
    println!("\nResults are in {}", out_dir.canonicalize()?.display());

    Ok(())
}

async fn run(node: &str, scenarios: &[Scenario], settings: &Settings) -> Result<Results, BenchError> {
    eprintln!("Creating keyspace {KEYSPACE} on {node}");
    let ctx = Ctx::setup(node).await?;
    let mut measured = Vec::with_capacity(scenarios.len());

    for (i, scenario) in scenarios.iter().enumerate() {
        harness::verify(*scenario, &ctx).await?;

        let samples = harness::measure(*scenario, &ctx, settings).await?;
        let result = ScenarioResult::new(*scenario, &Comparison::from_samples(&samples)?, &samples);

        eprintln!(
            "[{:>2}/{}] {:<42} native {:>10}  charybdis {:>10}  {:>7}",
            i + 1,
            scenarios.len(),
            result.title(),
            report::format_time(result.native_us),
            report::format_time(result.charybdis_us),
            report::format_difference(result.difference),
        );
        measured.push(result);
    }

    ctx.teardown().await?;

    Ok(Results {
        date: Utc::now().format("%Y-%m-%d").to_string(),
        environment: Environment::detect(ctx.scylla_version.clone()),
        rounds: settings.rounds,
        round_ms: u64::try_from(settings.round_time.as_millis())?,
        scenarios: measured,
    })
}
