# Charybdis vs. the ScyllaDB driver alone

This benchmark runs every operation that Charybdis provides next to the same operation written with
the [ScyllaDB Rust driver](https://github.com/scylladb/scylla-rust-driver) alone, and measures how much
time Charybdis adds. The results are in the [main README](../charybdis/README.md#performance).

## What is compared

For each scenario in [`src/scenarios.rs`](src/scenarios.rs), the two sides do the same work:

- **The same CQL.** `cargo test -p charybdis_bench` checks that the statements of the native side are
  the ones Charybdis generates.
- **The same prepared statements and connections.** Charybdis executes on a `CachingSession`. The
  native side prepares its statements once, up front, and executes them on the driver's `Session`
  inside that same caching session.
- **The same values and rows.** The native side binds and reads plain structs with the driver's own
  derive macros (`SerializeRow`, `DeserializeRow`), as Charybdis models do.

What is left is the work of Charybdis itself: building the query, looking up its prepared statement in
the cache, and handing back models.

## How it is measured

- **One request at a time.** With the database on the same machine, a request takes tens of
  microseconds, so the time of the client is as visible as it gets. Over a network, the share of
  Charybdis is smaller still.
- **Interleaved rounds.** Each scenario runs 30 rounds. A round runs both sides back to back, for about
  200 ms each, in the order native, Charybdis, then Charybdis, native (ABBA). A change of the database
  over time, such as a flush or a compaction, weighs on both sides alike.
- **Paired difference.** The difference is the geometric mean of the ratios of the rounds, with a 95%
  confidence interval. The time of each side is the geometric mean of its rounds, so that the
  two times differ by exactly that difference.
- **Checked work.** Before measuring, each scenario runs once on both sides, and both must return the
  rows it expects.

## Running it

It needs a ScyllaDB node. It creates the keyspace `charybdis_bench`, dropping it first if it exists,
and drops it at the end. For numbers to publish, start from a fresh node: the lightweight transactions
of every run stay in `system.paxos`, and after a few runs they slow down later ones.

```sh
docker run -d --name charybdis-bench-scylla -p 9042:9042 --cpuset-cpus 8,10 \
    scylladb/scylla:2026.3.5 --smp 2 --memory 4G --overprovisioned 0 --developer-mode 1

SCYLLA_URI=127.0.0.1:9042 taskset -c 0-7 cargo bench -p charybdis_bench
```

The database and the client run on separate cores (`--cpuset-cpus` and `taskset`), so that neither
slows down the other. Arguments select scenarios by id: `cargo bench -p charybdis_bench -- find`
runs the scenarios whose id contains `find`.

| Variable                    | Default                      | Meaning                                       |
|-----------------------------|------------------------------|-----------------------------------------------|
| `SCYLLA_URI`                | `127.0.0.1:9042`             | The node to connect to                        |
| `CHARYBDIS_BENCH_ROUNDS`    | `30`                         | Rounds per scenario                           |
| `CHARYBDIS_BENCH_ROUND_MS`  | `200`                        | Time of each side in a round                  |
| `CHARYBDIS_BENCH_WARMUP_MS` | `1000`                       | Warm-up of each scenario                      |
| `CHARYBDIS_BENCH_OUT`       | `target/tmp/charybdis-bench` | Where the results are written (1)             |
| `CHARYBDIS_BENCH_SETUP`     |                              | A line on the setup, printed under the chart  |

(1) Cargo runs benchmarks in the directory of their package, so a relative path starts from
`charybdis-bench`.

A run writes `results.json`, the table `results.md` and the chart `benchmarks.svg`.

## Updating the results of the README

```sh
CHARYBDIS_BENCH_OUT=results \
CHARYBDIS_BENCH_SETUP="One ScyllaDB node in Docker on the same machine: ..." \
SCYLLA_URI=127.0.0.1:9042 taskset -c 0-7 cargo bench -p charybdis_bench
```

The README shows `results/benchmarks.svg` from `main`, a sentence saying that the difference is noise,
and a sample of four operations from `results/results.md`: before committing the results, check that
the sentence still holds and update the sample. To draw the chart and the table again from a results
file, without running the benchmark:

```sh
cargo run -p charybdis_bench --bin render -- charybdis-bench/results/results.json
```
