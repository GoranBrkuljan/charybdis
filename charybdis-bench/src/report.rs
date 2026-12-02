//! The results of a run, written as JSON and rendered as tables and as the chart of the README.

use std::fmt::Write;

use serde::{Deserialize, Serialize};

use crate::harness::{Comparison, Samples};
use crate::scenarios::{Category, Scenario};

#[derive(Debug, Serialize, Deserialize)]
pub struct Results {
    pub date: String,
    pub environment: Environment,
    pub rounds: usize,
    pub round_ms: u64,
    pub scenarios: Vec<ScenarioResult>,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct Environment {
    pub scylla: String,
    #[serde(default = "unknown")]
    pub charybdis: String,
    #[serde(default = "unknown")]
    pub driver: String,
    pub cpu: String,
    pub client_threads: usize,
    /// How the database and the client were set up, from `CHARYBDIS_BENCH_SETUP`.
    pub setup: Option<String>,
}

impl Environment {
    pub fn detect(scylla: String) -> Environment {
        let lock = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/../Cargo.lock")).unwrap_or_default();

        Environment {
            scylla,
            charybdis: locked_version(&lock, "charybdis").unwrap_or_else(unknown),
            driver: locked_version(&lock, "scylla").unwrap_or_else(unknown),
            cpu: cpu_model().unwrap_or_else(unknown),
            client_threads: std::thread::available_parallelism().map_or(1, usize::from),
            setup: std::env::var("CHARYBDIS_BENCH_SETUP").ok(),
        }
    }
}

fn unknown() -> String {
    "unknown".to_string()
}

/// The version of a package in a `Cargo.lock`.
fn locked_version(lock: &str, package: &str) -> Option<String> {
    let entry = format!("name = \"{package}\"\nversion = \"");
    let start = lock.find(&entry)? + entry.len();
    let length = lock[start..].find('"')?;

    Some(lock[start..start + length].to_string())
}

fn cpu_model() -> Option<String> {
    let cpuinfo = std::fs::read_to_string("/proc/cpuinfo").ok()?;

    cpuinfo
        .lines()
        .find(|line| line.starts_with("model name"))
        .and_then(|line| line.split_once(':'))
        .map(|(_, model)| model.trim().to_string())
}

#[derive(Debug, Serialize, Deserialize)]
pub struct ScenarioResult {
    pub id: String,
    pub label: String,
    pub api: String,
    pub category: Category,
    pub rows: usize,
    /// The time of one operation, in microseconds: the geometric mean of the rounds.
    pub native_us: f64,
    pub charybdis_us: f64,
    /// How much longer an operation takes with Charybdis: 0.01 is 1% longer.
    pub difference: f64,
    /// The 95% confidence interval of `difference`.
    pub difference_low: f64,
    pub difference_high: f64,
    pub ops_per_round: u64,
    /// The time of one operation in every round, in microseconds, in the order they ran.
    #[serde(default)]
    pub native_rounds_us: Vec<f64>,
    #[serde(default)]
    pub charybdis_rounds_us: Vec<f64>,
}

impl ScenarioResult {
    pub fn new(scenario: Scenario, comparison: &Comparison, samples: &Samples) -> ScenarioResult {
        let microseconds = |times: &[f64]| times.iter().map(|time| time * 1e6).collect();

        ScenarioResult {
            id: scenario.id().to_string(),
            label: scenario.label().to_string(),
            api: scenario.api().to_string(),
            category: scenario.category(),
            rows: scenario.rows(),
            native_us: comparison.native * 1e6,
            charybdis_us: comparison.charybdis * 1e6,
            difference: comparison.difference,
            difference_low: comparison.difference_low,
            difference_high: comparison.difference_high,
            ops_per_round: samples.ops_per_round,
            native_rounds_us: microseconds(&samples.native),
            charybdis_rounds_us: microseconds(&samples.charybdis),
        }
    }

    /// The label, with the number of rows when an operation works on more than one.
    pub fn title(&self) -> String {
        if self.rows > 1 {
            format!("{} ({} rows)", self.label, thousands(self.rows))
        } else {
            self.label.clone()
        }
    }
}

pub fn format_time(us: f64) -> String {
    if us >= 1000.0 {
        format!("{:.2} ms", us / 1000.0)
    } else if us >= 100.0 {
        format!("{us:.0} µs")
    } else {
        format!("{us:.1} µs")
    }
}

pub fn format_difference(difference: f64) -> String {
    let percent = difference * 100.0;
    // a negative zero would print as "-0.0%"
    let percent = if percent.abs() < 0.05 { 0.0 } else { percent };

    format!("{percent:+.1}%").replace('-', "−")
}

fn thousands(number: usize) -> String {
    let digits = number.to_string();
    let mut grouped = String::with_capacity(digits.len() + digits.len() / 3);

    for (i, digit) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            grouped.push(',');
        }
        grouped.push(digit);
    }

    grouped
}

pub fn console_table(results: &Results) -> String {
    let mut table = String::new();
    let _ = writeln!(
        table,
        "\n{:<42} {:>10} {:>10} {:>9}   95% CI",
        "Scenario", "Native", "Charybdis", "Diff."
    );

    for scenario in &results.scenarios {
        let _ = writeln!(
            table,
            "{:<42} {:>10} {:>10} {:>9}   {} to {}",
            scenario.title(),
            format_time(scenario.native_us),
            format_time(scenario.charybdis_us),
            format_difference(scenario.difference),
            format_difference(scenario.difference_low),
            format_difference(scenario.difference_high),
        );
    }

    table
}

// Markdown has no colors that GitHub, crates.io and docs.rs all show, but they all show emoji
const CHARYBDIS_FASTER: &str = "🟢";
const DRIVER_FASTER: &str = "🔴";

/// The smallest difference that `format_difference` does not print as zero.
const PRINTED_DIFFERENCE: f64 = 0.0005;

/// Marks the side that was faster, when the 95% confidence interval of the difference, as printed,
/// excludes zero.
fn faster_mark(scenario: &ScenarioResult) -> &'static str {
    if scenario.difference_high <= -PRINTED_DIFFERENCE {
        CHARYBDIS_FASTER
    } else if scenario.difference_low >= PRINTED_DIFFERENCE {
        DRIVER_FASTER
    } else {
        ""
    }
}

pub fn markdown_table(results: &Results) -> String {
    let mut table = String::from(
        "|   | Operation | Charybdis call | Driver alone | Charybdis | Difference (95% CI) |\n\
         |---|-----------|----------------|-------------:|----------:|--------------------:|\n",
    );

    for scenario in &results.scenarios {
        let _ = writeln!(
            table,
            "| {} | {} | `{}` | {} | {} | {} ({} to {}) |",
            faster_mark(scenario),
            scenario.title(),
            scenario.api,
            format_time(scenario.native_us),
            format_time(scenario.charybdis_us),
            format_difference(scenario.difference),
            format_difference(scenario.difference_low),
            format_difference(scenario.difference_high),
        );
    }

    let _ = writeln!(
        table,
        "\n{CHARYBDIS_FASTER} Charybdis was faster, {DRIVER_FASTER} the driver alone was faster. \
         No mark: the 95% confidence interval includes zero."
    );

    table
}

// The chart: a row per scenario with the time of both sides, and the difference drawn as a dot with its
// 95% confidence interval against a line at zero, the time of the driver alone. It brings its own
// surface and follows the light or dark theme of the viewer.

const WIDTH: f64 = 900.0;
const PADDING: f64 = 24.0;
const HEADER_BOTTOM: f64 = 120.0;
const GROUP_HEIGHT: f64 = 34.0;
const ROW_HEIGHT: f64 = 26.0;
const NATIVE_RIGHT: f64 = 424.0;
const CHARYBDIS_RIGHT: f64 = 516.0;
const PLOT_LEFT: f64 = 560.0;
const PLOT_RIGHT: f64 = 804.0;
const DIFFERENCE_RIGHT: f64 = WIDTH - PADDING;
const FOOTER_LINE_HEIGHT: f64 = 18.0;
/// About the characters of the secondary text that fit across the chart.
const FOOTER_CHARS: usize = 135;

/// The axis reaches at least this far on both sides of zero.
const AXIS_MIN: f64 = 0.05;
/// Differences beyond this are drawn at the edge.
const AXIS_LIMIT: f64 = 1.0;
const AXIS_STEPS: [f64; 7] = [0.01, 0.02, 0.025, 0.05, 0.10, 0.20, 0.50];
const AXIS_MAX_INTERVALS: f64 = 6.0;
/// Keeps a value that is a whole number of steps, give or take the rounding of floats, on its step.
const EPSILON: f64 = 1e-9;

const STYLE: &str = r#"
svg {
  --surface: #ffffff; --ring: rgba(11, 11, 11, 0.10); --ink: #191919; --ink-secondary: #666666;
  --grid: #e7e7e7; --axis: #c2c2c2; --series: #257de0;
}
@media (prefers-color-scheme: dark) {
  svg {
    --surface: #191919; --ring: rgba(255, 255, 255, 0.10); --ink: #efefef; --ink-secondary: #9c9c9c;
    --grid: #303030; --axis: #474747; --series: #338ced;
  }
}
text { font-family: system-ui, -apple-system, "Segoe UI", Roboto, sans-serif; font-size: 13px; fill: var(--ink); }
.surface { fill: var(--surface); stroke: var(--ring); stroke-width: 1; }
.title { font-size: 18px; font-weight: 600; }
.secondary { font-size: 12px; fill: var(--ink-secondary); }
.group { font-size: 12px; font-weight: 600; fill: var(--ink-secondary); }
.number { font-variant-numeric: tabular-nums; text-anchor: end; }
.end { text-anchor: end; }
.middle { text-anchor: middle; }
.grid { stroke: var(--grid); stroke-width: 1; }
.zero { stroke: var(--axis); stroke-width: 1; }
.interval { stroke: var(--series); stroke-width: 2; stroke-linecap: round; }
.ring { fill: var(--surface); }
.estimate { fill: var(--series); }
"#;

pub fn svg(results: &Results) -> String {
    let axis = Axis::new(&results.scenarios);

    // the top of every group header and row
    let mut layout = Vec::with_capacity(results.scenarios.len());
    let mut y = HEADER_BOTTOM;
    let mut previous = None;

    for scenario in &results.scenarios {
        let group = (previous != Some(scenario.category)).then_some(y);
        if group.is_some() {
            y += GROUP_HEIGHT;
        }
        previous = Some(scenario.category);
        layout.push((scenario, group, y));
        y += ROW_HEIGHT;
    }

    // what was measured on what
    let environment = &results.environment;
    let mut footer = environment
        .setup
        .as_deref()
        .map(|setup| wrap(setup, FOOTER_CHARS))
        .unwrap_or_default();
    footer.push(format!(
        "Charybdis {} · ScyllaDB Rust driver {} · ScyllaDB {}",
        environment.charybdis,
        environment.driver,
        short_version(&environment.scylla)
    ));
    footer.push(format!(
        "{} · {} rounds per side · {}",
        environment.cpu, results.rounds, results.date
    ));

    let plot_bottom = y + 8.0;
    let ticks_y = plot_bottom + 18.0;
    let directions_y = ticks_y + 18.0;
    let footer_y = directions_y + 34.0;
    let height = footer_y + FOOTER_LINE_HEIGHT * (footer.len().saturating_sub(1)) as f64 + 24.0;

    let mut svg = String::new();
    let _ = writeln!(
        svg,
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="{WIDTH}" height="{height}" viewBox="0 0 {WIDTH} {height}" role="img" aria-labelledby="title description">"#
    );
    let _ = writeln!(
        svg,
        r#"<title id="title">Charybdis compared with the ScyllaDB driver alone</title>"#
    );
    let _ = writeln!(
        svg,
        r#"<desc id="description">For {} operations, the time of one operation with the ScyllaDB driver alone and with Charybdis, and how much longer an operation takes with Charybdis, in percent, with a 95% confidence interval.</desc>"#,
        results.scenarios.len()
    );
    let _ = writeln!(svg, "<style>{STYLE}</style>");
    let _ = writeln!(
        svg,
        r#"<rect class="surface" x="0.5" y="0.5" width="{}" height="{}" rx="8"/>"#,
        WIDTH - 1.0,
        height - 1.0
    );

    // title and the way to read the chart
    let _ = writeln!(
        svg,
        r#"<text class="title" x="{PADDING}" y="40">Charybdis vs. the ScyllaDB driver alone</text>"#
    );
    let _ = writeln!(
        svg,
        r#"<text class="secondary" x="{PADDING}" y="64">Time of one operation, one request at a time: the same CQL, prepared, on the same connections.</text>"#
    );
    let _ = writeln!(
        svg,
        r#"<text class="secondary" x="{PADDING}" y="82">The dot is how much longer the operation takes with Charybdis, the line its 95% confidence interval.</text>"#
    );

    // column headers
    let header_y = HEADER_BOTTOM - 10.0;
    let _ = writeln!(
        svg,
        r#"<text class="secondary" x="{PADDING}" y="{header_y}">Operation</text>"#
    );
    let _ = writeln!(
        svg,
        r#"<text class="secondary end" x="{NATIVE_RIGHT}" y="{header_y}">Driver alone</text>"#
    );
    let _ = writeln!(
        svg,
        r#"<text class="secondary end" x="{CHARYBDIS_RIGHT}" y="{header_y}">Charybdis</text>"#
    );
    let _ = writeln!(
        svg,
        r#"<text class="secondary middle" x="{}" y="{header_y}">Difference</text>"#,
        (PLOT_LEFT + DIFFERENCE_RIGHT) / 2.0
    );

    // gridlines under the marks, the line at zero above the other gridlines
    for tick in axis.ticks.iter().filter(|tick| tick.abs() > EPSILON) {
        let tick_x = axis.x(*tick);
        let _ = writeln!(
            svg,
            r#"<line class="grid" x1="{tick_x:.1}" y1="{HEADER_BOTTOM}" x2="{tick_x:.1}" y2="{plot_bottom}"/>"#
        );
    }
    let zero_x = axis.x(0.0);
    let _ = writeln!(
        svg,
        r#"<line class="zero" x1="{zero_x:.1}" y1="{HEADER_BOTTOM}" x2="{zero_x:.1}" y2="{plot_bottom}"/>"#
    );

    for (scenario, group, top) in layout {
        if let Some(group_top) = group {
            let _ = writeln!(
                svg,
                r#"<text class="group" x="{PADDING}" y="{:.1}">{}</text>"#,
                group_top + GROUP_HEIGHT - 10.0,
                escape(scenario.category.label())
            );
        }

        let middle = top + ROW_HEIGHT / 2.0;
        let baseline = middle + 4.5;
        let _ = writeln!(
            svg,
            r#"<text x="{PADDING}" y="{baseline:.1}">{}</text>"#,
            escape(&scenario.title())
        );
        let _ = writeln!(
            svg,
            r#"<text class="number" x="{NATIVE_RIGHT}" y="{baseline:.1}">{}</text>"#,
            format_time(scenario.native_us)
        );
        let _ = writeln!(
            svg,
            r#"<text class="number" x="{CHARYBDIS_RIGHT}" y="{baseline:.1}">{}</text>"#,
            format_time(scenario.charybdis_us)
        );

        let estimates = [scenario.difference, scenario.difference_low, scenario.difference_high];
        if estimates.iter().all(|estimate| estimate.is_finite()) {
            let _ = writeln!(
                svg,
                r#"<line class="interval" x1="{:.1}" y1="{middle:.1}" x2="{:.1}" y2="{middle:.1}"/>"#,
                axis.x(scenario.difference_low),
                axis.x(scenario.difference_high)
            );
            let dot_x = axis.x(scenario.difference);
            let _ = writeln!(
                svg,
                r#"<circle class="ring" cx="{dot_x:.1}" cy="{middle:.1}" r="6.5"/><circle class="estimate" cx="{dot_x:.1}" cy="{middle:.1}" r="4.5"/>"#
            );
            let _ = writeln!(
                svg,
                r#"<text class="number" x="{DIFFERENCE_RIGHT}" y="{baseline:.1}">{}</text>"#,
                format_difference(scenario.difference)
            );
        }
    }

    // the axis below the rows, with the directions pointing away from zero
    for tick in &axis.ticks {
        let _ = writeln!(
            svg,
            r#"<text class="secondary middle" x="{:.1}" y="{ticks_y}">{}</text>"#,
            axis.x(*tick),
            format_tick(*tick)
        );
    }
    let _ = writeln!(
        svg,
        r#"<text class="secondary end" x="{:.1}" y="{directions_y}">← faster</text>"#,
        zero_x - 8.0
    );
    let _ = writeln!(
        svg,
        r#"<text class="secondary" x="{:.1}" y="{directions_y}">slower →</text>"#,
        zero_x + 8.0
    );

    for (i, line) in footer.iter().enumerate() {
        let _ = writeln!(
            svg,
            r#"<text class="secondary" x="{PADDING}" y="{:.1}">{}</text>"#,
            footer_y + FOOTER_LINE_HEIGHT * i as f64,
            escape(line)
        );
    }

    svg.push_str("</svg>\n");
    svg
}

/// The axis of the differences. It holds zero and every confidence interval, reaches at least
/// `AXIS_MIN` on both sides of zero, and ends on whole steps of a round size.
struct Axis {
    low: f64,
    high: f64,
    ticks: Vec<f64>,
}

impl Axis {
    fn new(scenarios: &[ScenarioResult]) -> Axis {
        let (low, high) = scenarios
            .iter()
            .flat_map(|scenario| [scenario.difference_low, scenario.difference_high])
            .filter(|difference| difference.is_finite())
            .fold((-AXIS_MIN, AXIS_MIN), |(low, high), difference| {
                (low.min(difference), high.max(difference))
            });
        let low = low.max(-AXIS_LIMIT);
        let high = high.min(AXIS_LIMIT);

        let step = AXIS_STEPS
            .into_iter()
            .find(|step| Self::last_step(high, *step) - Self::first_step(low, *step) <= AXIS_MAX_INTERVALS)
            .unwrap_or(AXIS_STEPS[AXIS_STEPS.len() - 1]);
        let first = Self::first_step(low, step) as i64;
        let last = Self::last_step(high, step) as i64;

        Axis {
            low: first as f64 * step,
            high: last as f64 * step,
            ticks: (first..=last).map(|i| i as f64 * step).collect(),
        }
    }

    fn first_step(low: f64, step: f64) -> f64 {
        (low / step + EPSILON).floor()
    }

    fn last_step(high: f64, step: f64) -> f64 {
        (high / step - EPSILON).ceil()
    }

    fn x(&self, difference: f64) -> f64 {
        let clamped = difference.clamp(self.low, self.high);

        PLOT_LEFT + (clamped - self.low) / (self.high - self.low) * (PLOT_RIGHT - PLOT_LEFT)
    }
}

/// Breaks a text into lines of at most `width` characters, between words.
fn wrap(text: &str, width: usize) -> Vec<String> {
    let mut lines = Vec::new();
    let mut line = String::new();

    for word in text.split_whitespace() {
        if !line.is_empty() && line.chars().count() + 1 + word.chars().count() > width {
            lines.push(std::mem::take(&mut line));
        }
        if !line.is_empty() {
            line.push(' ');
        }
        line.push_str(word);
    }
    if !line.is_empty() {
        lines.push(line);
    }

    lines
}

fn format_tick(difference: f64) -> String {
    // one decimal, so that 3 steps of 5% print as 15% and not 15.000000000000002%
    let percent = (difference * 1000.0).round() / 10.0;

    if percent == 0.0 {
        "0%".to_string()
    } else if percent.fract() == 0.0 {
        format!("{percent:+.0}%").replace('-', "−")
    } else {
        format!("{percent:+.1}%").replace('-', "−")
    }
}

/// `2026.3.5-0.20261103.76a3b0773cfe` is ScyllaDB 2026.3.5.
fn short_version(version: &str) -> &str {
    version.split('-').next().unwrap_or(version)
}

fn escape(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_are_formatted_for_reading() {
        assert_eq!(format_time(98.14), "98.1 µs");
        assert_eq!(format_time(412.6), "413 µs");
        assert_eq!(format_time(2345.0), "2.35 ms");
        assert_eq!(format_difference(0.0123), "+1.2%");
        assert_eq!(format_difference(-0.0123), "−1.2%");
        assert_eq!(format_difference(-0.0001), "+0.0%");
        assert_eq!(thousands(1000), "1,000");
        assert_eq!(thousands(100), "100");
        assert_eq!(thousands(1234567), "1,234,567");
        assert_eq!(format_tick(0.0), "0%");
        assert_eq!(format_tick(0.025), "+2.5%");
        assert_eq!(format_tick(-0.05), "−5%");
        assert_eq!(short_version("2026.3.5-0.20261103.76a3b0773cfe"), "2026.3.5");
    }

    #[test]
    fn versions_are_read_from_the_lock_file() {
        let lock = "[[package]]\nname = \"scylla\"\nversion = \"1.10.0\"\n\n\
                    [[package]]\nname = \"scylla-cql\"\nversion = \"3.0.0\"\n";

        assert_eq!(locked_version(lock, "scylla").as_deref(), Some("1.10.0"));
        assert_eq!(locked_version(lock, "scylla-cql").as_deref(), Some("3.0.0"));
        assert_eq!(locked_version(lock, "charybdis"), None);
    }

    fn scenario(difference_low: f64, difference_high: f64) -> ScenarioResult {
        ScenarioResult {
            id: "insert".to_string(),
            label: "Insert".to_string(),
            api: "user.insert()".to_string(),
            category: Category::Write,
            rows: 1,
            native_us: 20.0,
            charybdis_us: 20.2,
            difference: (difference_low + difference_high) / 2.0,
            difference_low,
            difference_high,
            ops_per_round: 1000,
            native_rounds_us: Vec::new(),
            charybdis_rounds_us: Vec::new(),
        }
    }

    #[test]
    fn the_faster_side_is_marked_when_the_interval_excludes_zero() {
        assert_eq!(faster_mark(&scenario(-0.03, -0.01)), CHARYBDIS_FASTER);
        assert_eq!(faster_mark(&scenario(0.01, 0.03)), DRIVER_FASTER);
        assert_eq!(faster_mark(&scenario(-0.01, 0.01)), "");
        // printed as "+0.0% to +1.6%"
        assert_eq!(format_difference(0.0004), "+0.0%");
        assert_eq!(faster_mark(&scenario(0.0004, 0.016)), "");
    }

    #[test]
    fn the_axis_holds_every_interval() {
        let assert_axis = |axis: Axis, low: f64, high: f64, ticks: usize| {
            assert!((axis.low - low).abs() < EPSILON, "low {} instead of {low}", axis.low);
            assert!(
                (axis.high - high).abs() < EPSILON,
                "high {} instead of {high}",
                axis.high
            );
            assert_eq!(axis.ticks.len(), ticks);
            assert!(axis.ticks.iter().any(|tick| tick.abs() < EPSILON), "no tick at zero");
        };

        // small differences: the minimal extent on both sides, in steps of 2%
        assert_axis(Axis::new(&[scenario(-0.01, 0.02)]), -0.06, 0.06, 7);
        // a large difference on one side widens that side only
        assert_axis(
            Axis::new(&[scenario(-0.01, 0.02), scenario(0.117, 0.203)]),
            -0.05,
            0.25,
            7,
        );
        // values that are not numbers are left out
        assert_axis(Axis::new(&[scenario(f64::NAN, 0.02)]), -0.06, 0.06, 7);
        // absurd values end at the limit
        assert_axis(Axis::new(&[scenario(-2.0, 0.0)]), -1.0, 0.2, 7);

        let axis = Axis::new(&[scenario(-0.01, 0.02)]);
        assert_eq!(axis.x(-0.06), PLOT_LEFT);
        assert_eq!(axis.x(0.06), PLOT_RIGHT);
        assert_eq!(axis.x(1.0), PLOT_RIGHT);
        assert!((axis.x(0.0) - (PLOT_LEFT + PLOT_RIGHT) / 2.0).abs() < EPSILON);
    }

    #[test]
    fn footer_lines_break_between_words() {
        assert_eq!(wrap("one two three", 7), vec!["one two", "three"]);
        assert_eq!(wrap("one two three", 100), vec!["one two three"]);
        assert_eq!(wrap("", 10), Vec::<String>::new());
        assert_eq!(format_tick(3.0 * 0.05), "+15%");
    }
}
