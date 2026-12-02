//! Measures the two sides of a scenario in alternating rounds.
//!
//! A database does not run at a constant speed: memtables are flushed, compactions start and caches
//! warm up. Measuring all operations of one side and then all of the other would let such a change
//! fall on one side only. Here every round runs both sides back to back, in the order native,
//! Charybdis, then Charybdis, native (ABBA), so that a change over time weighs on both sides alike.
//! The difference between the sides is estimated from the ratios of these pairs of measurements.

use std::time::{Duration, Instant};

use crate::scenarios::{Scenario, Side};
use crate::setup::{BenchError, Ctx};

pub struct Settings {
    pub rounds: usize,
    pub round_time: Duration,
    pub warmup_time: Duration,
}

impl Settings {
    pub const DEFAULT_ROUNDS: u64 = 30;
    pub const DEFAULT_ROUND_MS: u64 = 200;
    pub const DEFAULT_WARMUP_MS: u64 = 1000;

    /// Reads `CHARYBDIS_BENCH_ROUNDS`, `CHARYBDIS_BENCH_ROUND_MS` and `CHARYBDIS_BENCH_WARMUP_MS`.
    pub fn from_env() -> Result<Settings, BenchError> {
        let rounds = env_number("CHARYBDIS_BENCH_ROUNDS", Self::DEFAULT_ROUNDS)?;
        if rounds < 2 {
            return Err("CHARYBDIS_BENCH_ROUNDS must be at least 2".into());
        }

        Ok(Settings {
            rounds: usize::try_from(rounds)?,
            round_time: Duration::from_millis(env_number("CHARYBDIS_BENCH_ROUND_MS", Self::DEFAULT_ROUND_MS)?),
            warmup_time: Duration::from_millis(env_number("CHARYBDIS_BENCH_WARMUP_MS", Self::DEFAULT_WARMUP_MS)?),
        })
    }
}

fn env_number(name: &str, default: u64) -> Result<u64, BenchError> {
    let Ok(value) = std::env::var(name) else {
        return Ok(default);
    };

    match value.parse::<u64>() {
        Ok(number) if number > 0 => Ok(number),
        _ => Err(format!("{name} must be a whole number above zero, not {value:?}").into()),
    }
}

/// The time of one operation, in seconds, in every round.
pub struct Samples {
    pub native: Vec<f64>,
    pub charybdis: Vec<f64>,
    pub ops_per_round: u64,
}

/// Runs both sides once and checks that each wrote or read the rows that the scenario expects.
pub async fn verify(scenario: Scenario, ctx: &Ctx) -> Result<(), BenchError> {
    let expected = scenario.rows();

    for side in [Side::Native, Side::Charybdis] {
        let rows = scenario.run(side, ctx).await?;

        if rows != expected {
            return Err(format!(
                "{}: the {side:?} side returned {rows} rows instead of {expected}",
                scenario.id()
            )
            .into());
        }
    }

    Ok(())
}

pub async fn measure(scenario: Scenario, ctx: &Ctx, settings: &Settings) -> Result<Samples, BenchError> {
    let ops_per_round = warm_up(scenario, ctx, settings).await?;
    let mut samples = Samples {
        native: Vec::with_capacity(settings.rounds),
        charybdis: Vec::with_capacity(settings.rounds),
        ops_per_round,
    };

    for round in 0..settings.rounds {
        let order = if round.is_multiple_of(2) {
            [Side::Native, Side::Charybdis]
        } else {
            [Side::Charybdis, Side::Native]
        };

        for side in order {
            let start = Instant::now();
            for _ in 0..ops_per_round {
                scenario.run(side, ctx).await?;
            }
            let per_op = start.elapsed().as_secs_f64() / ops_per_round as f64;

            match side {
                Side::Native => samples.native.push(per_op),
                Side::Charybdis => samples.charybdis.push(per_op),
            }
        }
    }

    Ok(samples)
}

/// Runs both sides for the warm-up time and returns how many operations of the slower side fill a
/// round.
async fn warm_up(scenario: Scenario, ctx: &Ctx, settings: &Settings) -> Result<u64, BenchError> {
    let mut ops = 0u32;
    let mut native_time = Duration::ZERO;
    let mut charybdis_time = Duration::ZERO;
    let start = Instant::now();

    while start.elapsed() < settings.warmup_time || ops == 0 {
        let op_start = Instant::now();
        scenario.run(Side::Native, ctx).await?;
        native_time += op_start.elapsed();

        let op_start = Instant::now();
        scenario.run(Side::Charybdis, ctx).await?;
        charybdis_time += op_start.elapsed();

        ops += 1;
    }

    let per_op = native_time.max(charybdis_time).as_secs_f64() / f64::from(ops);
    let ops_per_round = settings.round_time.as_secs_f64() / per_op;

    if !ops_per_round.is_finite() || ops_per_round < 1.0 {
        return Ok(1);
    }

    Ok(ops_per_round.floor() as u64)
}

/// The two sides of a scenario compared.
pub struct Comparison {
    /// The time of one operation, in seconds: the geometric mean of the rounds. `charybdis / native`
    /// is `1 + difference`.
    pub native: f64,
    pub charybdis: f64,
    /// How much longer an operation takes with Charybdis: 0.01 is 1% longer, -0.01 is 1% shorter.
    pub difference: f64,
    /// The 95% confidence interval of `difference`.
    pub difference_low: f64,
    pub difference_high: f64,
}

impl Comparison {
    /// The difference is the geometric mean of the ratios of the rounds, with a confidence interval
    /// from Student's t distribution of their logarithms.
    pub fn from_samples(samples: &Samples) -> Result<Comparison, BenchError> {
        let native = samples.native.iter().map(|time| time.ln()).collect::<Vec<f64>>();
        let charybdis = samples.charybdis.iter().map(|time| time.ln()).collect::<Vec<f64>>();

        if native.len() < 2
            || native.len() != charybdis.len()
            || native.iter().chain(&charybdis).any(|time| !time.is_finite())
        {
            return Err("a comparison needs at least two rounds of both sides, with times above zero".into());
        }

        let log_ratios = native
            .iter()
            .zip(&charybdis)
            .map(|(native, charybdis)| charybdis - native)
            .collect::<Vec<f64>>();
        let count = log_ratios.len() as f64;
        let mean = log_ratios.iter().sum::<f64>() / count;
        let variance = log_ratios.iter().map(|ratio| (ratio - mean).powi(2)).sum::<f64>() / (count - 1.0);
        let margin = t_quantile_975(count - 1.0) * (variance / count).sqrt();

        Ok(Comparison {
            native: (native.iter().sum::<f64>() / count).exp(),
            charybdis: (charybdis.iter().sum::<f64>() / count).exp(),
            difference: mean.exp() - 1.0,
            difference_low: (mean - margin).exp() - 1.0,
            difference_high: (mean + margin).exp() - 1.0,
        })
    }
}

/// The 97.5th percentile of Student's t distribution, the factor of a two-sided 95% confidence
/// interval. A Cornish-Fisher expansion around the normal distribution, within 1% of the exact value
/// from 2 degrees of freedom and within 0.01% from 20.
fn t_quantile_975(degrees_of_freedom: f64) -> f64 {
    const Z: f64 = 1.959_963_984_540_054;

    let z3 = Z.powi(3);
    let z5 = Z.powi(5);
    let z7 = Z.powi(7);
    let z9 = Z.powi(9);
    let g1 = (z3 + Z) / 4.0;
    let g2 = (5.0 * z5 + 16.0 * z3 + 3.0 * Z) / 96.0;
    let g3 = (3.0 * z7 + 19.0 * z5 + 17.0 * z3 - 15.0 * Z) / 384.0;
    let g4 = (79.0 * z9 + 776.0 * z7 + 1482.0 * z5 - 1920.0 * z3 - 945.0 * Z) / 92160.0;
    let v = degrees_of_freedom;

    Z + g1 / v + g2 / v.powi(2) + g3 / v.powi(3) + g4 / v.powi(4)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn t_quantile_matches_tables() {
        // two-sided 95% values of Student's t distribution
        for (degrees_of_freedom, expected) in [(2.0, 4.303), (5.0, 2.571), (10.0, 2.228), (29.0, 2.045), (100.0, 1.984)]
        {
            let quantile = t_quantile_975(degrees_of_freedom);

            assert!(
                (quantile - expected).abs() / expected < 0.01,
                "{degrees_of_freedom}: {quantile} instead of {expected}"
            );
        }
    }

    #[test]
    fn equal_sides_differ_by_nothing() {
        let samples = Samples {
            native: vec![1.0, 2.0, 3.0, 4.0],
            charybdis: vec![1.0, 2.0, 3.0, 4.0],
            ops_per_round: 1,
        };
        let comparison = Comparison::from_samples(&samples).expect("valid samples");

        assert_eq!(comparison.difference, 0.0);
        assert_eq!(comparison.difference_low, 0.0);
        assert_eq!(comparison.difference_high, 0.0);
        // the geometric mean of 1, 2, 3 and 4
        assert!((comparison.native - 24f64.powf(0.25)).abs() < 1e-12);
        assert_eq!(comparison.native, comparison.charybdis);
    }

    #[test]
    fn a_steady_slowdown_is_found_despite_a_trend() {
        // the database gets slower over the rounds, Charybdis takes 2% longer in every round
        let native = (1..=30).map(|round| 100.0 + round as f64).collect::<Vec<f64>>();
        let charybdis = native.iter().map(|time| time * 1.02).collect::<Vec<f64>>();
        let comparison = Comparison::from_samples(&Samples {
            native,
            charybdis,
            ops_per_round: 1,
        })
        .expect("valid samples");

        assert!((comparison.difference - 0.02).abs() < 1e-9);
        assert!(comparison.difference_low <= comparison.difference);
        assert!(comparison.difference_high >= comparison.difference);
        // the times agree with the difference
        assert!((comparison.charybdis / comparison.native - 1.02).abs() < 1e-9);
    }

    #[test]
    fn rounds_without_time_are_rejected() {
        let samples = Samples {
            native: vec![0.0, 1.0],
            charybdis: vec![1.0, 1.0],
            ops_per_round: 1,
        };

        assert!(Comparison::from_samples(&samples).is_err());
    }
}
