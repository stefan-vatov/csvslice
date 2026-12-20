# csvslice

Zero-dependency Rust library (`csvslice-core`) and CLI (`csvslice`) for selecting, filtering, summarizing, and converting UTF-8 CSV files (or stdin) to JSONL.

## Features

- **Zero runtime dependencies** — both `csvslice-core` and the `csvslice` binary use only the Rust standard library.
- **RFC-style quoted CSV parsing** — handles quoted fields, escaped quotes, embedded newlines, custom `--delimiter`, and leading UTF-8 BOMs.
- **Unix path safety** — reads arbitrary OS file paths cleanly without failing on non-UTF-8 Unix filenames.
- **Four composable commands** — `select`, `filter`, `stats`, and `to-jsonl` with clean exit-code discipline.

## Installation

```sh
cargo install --path csvslice
```

## CLI Usage

```sh
# Select columns by header name or 1-based index
csvslice select --columns name,1 data.csv

# Filter rows with ==, !=, <, <=, >, >=, contains
csvslice filter --column score --op '>=' --value 10 data.csv

# Compute per-column summary statistics
csvslice stats data.csv

# Convert CSV rows to newline-delimited JSON from stdin
csvslice to-jsonl < data.csv

# Custom delimiter (e.g. TSV or semicolon-separated)
csvslice select --delimiter ';' --columns id,email data.csv
```

## Library Usage

```rust
use csvslice_core::{Column, Csv};

let csv = Csv::parse("name,score\nalice,42\nbob,17\n", b',').unwrap();
let projected = csv.select(&[Column::Name("name")]).unwrap();
assert_eq!(projected.rows().len(), 2);
```

## Development

```sh
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
```

## License

MIT — see [LICENSE](LICENSE).
