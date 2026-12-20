use std::fs;
use std::io::Write;
use std::path::PathBuf;
use std::process::{Command, Output, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};

use csvslice_core::{Column, Csv, Operator};

const INPUT: &str = "id,team,note,score,empty\r\n1,red,\"a,b\nsay \"\"hi\"\"\",10,\n2,blue,\"back\\slash\r\ncafé\",2,\"\"\r\n";

struct Fixture {
    directory: PathBuf,
}

impl Fixture {
    fn new(input: &str) -> Self {
        static NEXT_ID: AtomicUsize = AtomicUsize::new(0);

        let directory = std::env::temp_dir().join(format!(
            "csvslice-{}-{}",
            std::process::id(),
            NEXT_ID.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&directory).unwrap();
        fs::write(directory.join("input.csv"), input).unwrap();
        Self { directory }
    }

    fn run(&self, args: &[&str]) -> Output {
        cli()
            .args(args)
            .arg(self.directory.join("input.csv"))
            .output()
            .unwrap()
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.directory);
    }
}

fn cli() -> Command {
    Command::new(env!("CARGO_BIN_EXE_csvslice"))
}

fn stdin(args: &[&str], input: impl AsRef<[u8]>) -> Output {
    let mut child = cli()
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(input.as_ref())
        .unwrap();
    child.wait_with_output().unwrap()
}

fn successful(output: Output) -> Vec<u8> {
    assert!(
        output.status.success(),
        "exit status {}: {}",
        output.status,
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(output.stderr.is_empty());
    output.stdout
}

fn exit_two_with_empty_stdout(output: Output, message: &str) {
    assert_eq!(output.status.code(), Some(2), "{output:?}");
    assert!(output.stdout.is_empty(), "{output:?}");
    let stderr = String::from_utf8(output.stderr).unwrap();
    assert!(stderr.contains(message), "{stderr:?} lacks {message:?}");
}

#[test]
fn all_commands_accept_a_file_and_stdin() {
    let fixture = Fixture::new(INPUT);
    let select = &["select", "--columns", "note,1"];
    let filter = &["filter", "--column", "score", "--op", ">=", "--value", "2"];
    let stats = &["stats"];
    let jsonl = &["to-jsonl"];

    for (args, expected) in [
        (
            select.as_slice(),
            "note,id\r\n\"a,b\nsay \"\"hi\"\"\",1\r\n\"back\\slash\r\ncafé\",2\r\n",
        ),
        (
            filter.as_slice(),
            "id,team,note,score,empty\r\n1,red,\"a,b\nsay \"\"hi\"\"\",10,\r\n2,blue,\"back\\slash\r\ncafé\",2,\r\n",
        ),
        (
            stats.as_slice(),
            "rows=2\ncolumns=5\nfields=10\nempty_fields=2\n",
        ),
    ] {
        assert_eq!(successful(fixture.run(args)), expected.as_bytes());
        assert_eq!(successful(stdin(args, INPUT)), expected.as_bytes());
    }

    let from_file = successful(fixture.run(jsonl));
    assert_eq!(successful(stdin(jsonl, INPUT)), from_file);
    let jsonl = String::from_utf8(from_file).unwrap();
    assert!(jsonl.ends_with('\n'));
    let records = jsonl
        .lines()
        .map(serde_json::from_str::<Vec<String>>)
        .collect::<Result<Vec<_>, _>>()
        .unwrap();
    assert_eq!(
        records,
        [
            ["1", "red", "a,b\nsay \"hi\"", "10", ""],
            ["2", "blue", "back\\slash\r\ncafé", "2", ""],
        ]
    );
}

#[cfg(unix)]
#[test]
fn stats_reads_files_with_non_utf8_names() {
    use std::ffi::OsStr;
    use std::os::unix::ffi::OsStrExt;

    let fixture = Fixture::new(INPUT);
    let expected = b"rows=2\ncolumns=5\nfields=10\nempty_fields=2\n";
    for (name, args) in [
        (b"input-\xff.csv".as_slice(), &["stats"][..]),
        (b"-input-\xff.csv".as_slice(), &["stats", "--"][..]),
    ] {
        let name = OsStr::from_bytes(name);
        fs::write(fixture.directory.join(name), INPUT).unwrap();
        let output = cli()
            .current_dir(&fixture.directory)
            .args(args)
            .arg(name)
            .output()
            .unwrap();
        assert_eq!(successful(output), expected);
    }
}

#[cfg(unix)]
#[test]
fn non_utf8_options_and_text_values_leave_stdout_empty() {
    use std::ffi::OsStr;
    use std::os::unix::ffi::OsStrExt;

    let invalid_text = OsStr::from_bytes(b"\xff");
    for args in [
        &[][..],
        &["stats", "--delimiter"][..],
        &["select", "--column"][..],
        &["select", "--columns"][..],
        &["filter", "--value"][..],
    ] {
        exit_two_with_empty_stdout(
            cli().args(args).arg(invalid_text).output().unwrap(),
            "must be valid UTF-8",
        );
    }
    exit_two_with_empty_stdout(
        cli()
            .arg("stats")
            .arg(OsStr::from_bytes(b"-input-\xff.csv"))
            .output()
            .unwrap(),
        "unknown option",
    );
}

#[test]
fn custom_delimiter_and_exact_header_names_work_through_cli() {
    let args = [
        "select",
        "--delimiter",
        ";",
        "--column",
        "name:1",
        "--column",
        "note,x",
        "--column",
        "2",
        "-",
    ];
    let input = "note,x;1\n\"one;two\";\"v\"\"q\"\r\n";
    assert_eq!(
        successful(stdin(&args, input)),
        b"1;note,x;1\r\n\"v\"\"q\";\"one;two\";\"v\"\"q\"\r\n"
    );
}

#[test]
fn header_only_and_empty_input_have_defined_outputs() {
    assert_eq!(
        successful(stdin(&["stats", "-"], "id,,note\r\n")),
        b"rows=0\ncolumns=3\nfields=0\nempty_fields=0\n"
    );
    assert_eq!(
        successful(stdin(&["stats"], "")),
        b"rows=0\ncolumns=0\nfields=0\nempty_fields=0\n"
    );
    assert!(successful(stdin(&["to-jsonl"], "id,note\r\n")).is_empty());
    let filter = &["filter", "--column", "1", "--op", "=", "--value", "absent"];
    assert_eq!(
        successful(stdin(filter, "id,note\n1,here\n")),
        b"id,note\r\n"
    );
    assert_eq!(successful(stdin(filter, "id,note\n")), b"id,note\r\n");
}

#[test]
fn jsonl_escapes_all_ascii_control_characters() {
    let controls = (0..=31).map(char::from).collect::<String>();
    let input = format!("field\n\"{controls}\"\n");
    let output = String::from_utf8(successful(stdin(&["to-jsonl"], input))).unwrap();
    assert_eq!(output.lines().count(), 1);
    assert_eq!(
        serde_json::from_str::<Vec<String>>(&output).unwrap(),
        [controls]
    );
}

#[test]
fn parse_errors_after_valid_records_leave_stdout_empty_for_every_command() {
    let commands: &[&[&str]] = &[
        &["select", "--columns", "2,1"],
        &["filter", "--column", "1", "--op", "=", "--value", "1"],
        &["stats"],
        &["to-jsonl"],
    ];
    let malformed = [
        (
            "2,un\"quoted\n3,ok\n",
            "record 3, line 4: quote in an unquoted field",
        ),
        (
            "2,\"first\r\nsecond",
            "record 3, line 5: unterminated quoted field",
        ),
        (
            "2,\"first\nsecond\"x\n3,ok\n",
            "record 3, line 5: unexpected character",
        ),
        ("2\n3,ok\n", "record 3, line 4: expected 2 fields, found 1"),
    ];

    for (suffix, message) in malformed {
        let input = format!("id,note\r\n1,\"valid\r\nrecord\"\n{suffix}");
        let fixture = Fixture::new(&input);
        for args in commands {
            exit_two_with_empty_stdout(stdin(args, &input), message);
            exit_two_with_empty_stdout(fixture.run(args), message);
        }
    }
}

#[test]
fn selection_numeric_usage_and_input_errors_leave_stdout_empty() {
    for (selector, message) in [
        ("id,missing", "unknown header name"),
        ("id,0", "outside the header width"),
        ("id,6", "outside the header width"),
    ] {
        exit_two_with_empty_stdout(stdin(&["select", "--columns", selector], INPUT), message);
    }

    let filter = &["filter", "--column", "score", "--op", ">", "--value", "0"];
    let input = "id,score\n1,10\n2,bad\n";
    exit_two_with_empty_stdout(stdin(filter, input), "record 3, line 3: field \"bad\"");
    exit_two_with_empty_stdout(
        Fixture::new(input).run(filter),
        "record 3, line 3: field \"bad\"",
    );
    exit_two_with_empty_stdout(
        stdin(
            &["filter", "--column", "id", "--op", "<=", "--value", "x"],
            INPUT,
        ),
        "filter operand \"x\"",
    );
    exit_two_with_empty_stdout(cli().arg("unknown").output().unwrap(), "unknown subcommand");
    exit_two_with_empty_stdout(
        cli().arg("select").output().unwrap(),
        "requires --columns or --column",
    );
    exit_two_with_empty_stdout(
        cli().args(["stats", "--delimiter", "\""]).output().unwrap(),
        "invalid delimiter",
    );
    exit_two_with_empty_stdout(stdin(&["stats"], b"header\n\xff\n"), "stdin:");
    let fixture = Fixture::new(INPUT);
    exit_two_with_empty_stdout(
        cli()
            .arg("stats")
            .arg(fixture.directory.join("missing.csv"))
            .output()
            .unwrap(),
        "missing.csv",
    );
}

#[test]
fn cli_matches_core_on_unicode_delimiters_and_ambiguous_headers() {
    let input = "1🦀1🦀private\r\n9007199254740993🦀\"a🦀b\"🦀omitted\n9007199254740994🦀\"\"🦀\"line\nend\"";
    let csv = Csv::parse(input, '🦀').unwrap();
    let stats = csv.stats();
    assert_eq!(
        (stats.rows, stats.columns, stats.fields, stats.empty_fields),
        (2, 3, 6, 1)
    );

    let selected = csv.select(&[Column::Index(2), Column::Name("1")]).unwrap();
    assert_eq!(
        selected,
        "1🦀1\r\n\"a🦀b\"🦀9007199254740993\r\n🦀9007199254740994\r\n"
    );
    let cases = [
        (&["select", "--columns", "2,name:1"][..], selected),
        (
            &[
                "filter",
                "--column",
                "name:1",
                "--op",
                ">",
                "--value",
                "9007199254740992",
            ][..],
            csv.filter(Column::Name("1"), Operator::GreaterThan, "9007199254740992")
                .unwrap(),
        ),
        (
            &["stats"][..],
            "rows=2\ncolumns=3\nfields=6\nempty_fields=1\n".to_owned(),
        ),
        (&["to-jsonl"][..], csv.to_jsonl()),
    ];
    for (args, expected) in cases {
        let args = [args, &["--delimiter", "🦀"]].concat();
        assert_eq!(successful(stdin(&args, input)), expected.as_bytes());
    }
}

#[test]
fn late_numeric_overflow_leaves_stdout_empty() {
    let args = ["filter", "--column", "value", "--op", ">", "--value", "0"];
    let input = "value,note\r\n1,\"valid\r\nrow\"\n1e309,overflow\n";
    exit_two_with_empty_stdout(stdin(&args, input), "record 3, line 4");
}
