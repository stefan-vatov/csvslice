use std::env;
use std::ffi::{OsStr, OsString};
use std::fmt;
use std::fs;
use std::io::{self, Read, Write};
use std::process::ExitCode;

use csvslice_core::{Column, Csv, Operator};

const HELP: &str = "\
Usage:
  csvslice select (--columns LIST | --column COLUMN)... [--delimiter CHAR] [FILE]
  csvslice filter --column COLUMN --op OP --value VALUE [--delimiter CHAR] [FILE]
  csvslice stats [--delimiter CHAR] [FILE]
  csvslice to-jsonl [--delimiter CHAR] [FILE]

FILE defaults to stdin and can be written as '-'. Use '--' before a path that
starts with '-'. The default delimiter is a comma.
COLUMN can be a header name or a one-based index. Prefix a name with 'name:'
to force name lookup. LIST is a comma-separated list of columns.
OP is one of '=', '!=', 'contains', '>', '>=', '<', '<='.
";

#[derive(Debug)]
enum Error {
    Usage(String),
    Input { path: OsString, source: io::Error },
    Csv(csvslice_core::Error),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Usage(message) => f.write_str(message),
            Self::Input { path, source } if path == "-" => write!(f, "stdin: {source}"),
            Self::Input { path, source } => write!(f, "reading {path:?}: {source}"),
            Self::Csv(error) => error.fmt(f),
        }
    }
}

impl From<csvslice_core::Error> for Error {
    fn from(value: csvslice_core::Error) -> Self {
        Self::Csv(value)
    }
}

enum Command<'a> {
    Select(Vec<Column<'a>>),
    Filter {
        column: Column<'a>,
        operator: Operator,
        value: &'a str,
    },
    Stats,
    ToJsonl,
}

struct Request<'a> {
    command: Command<'a>,
    delimiter: char,
    path: &'a OsStr,
}

fn main() -> ExitCode {
    let output = match run() {
        Ok(output) => output,
        Err(error) => {
            eprintln!("csvslice: {error}");
            return ExitCode::from(2);
        }
    };

    // A write failure can occur after some bytes reach stdout.
    let mut stdout = io::stdout().lock();
    match stdout
        .write_all(output.as_bytes())
        .and_then(|()| stdout.flush())
    {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("csvslice: writing stdout: {error}");
            ExitCode::FAILURE
        }
    }
}

fn run() -> Result<String, Error> {
    let args = env::args_os().skip(1).collect::<Vec<_>>();
    let Some(request) = parse_args(&args)? else {
        return Ok(HELP.to_owned());
    };

    // Fully validate and build the result before touching stdout.
    let csv = {
        let input = read_input(request.path)?;
        Csv::parse(&input, request.delimiter)?
    };
    let output = match request.command {
        Command::Select(columns) => csv.select(&columns)?,
        Command::Filter {
            column,
            operator,
            value,
        } => csv.filter(column, operator, value)?,
        Command::Stats => {
            let stats = csv.stats();
            format!(
                "rows={}\ncolumns={}\nfields={}\nempty_fields={}\n",
                stats.rows, stats.columns, stats.fields, stats.empty_fields
            )
        }
        Command::ToJsonl => csv.to_jsonl(),
    };
    Ok(output)
}

fn parse_args(args: &[OsString]) -> Result<Option<Request<'_>>, Error> {
    let (command, args) = args
        .split_first()
        .ok_or_else(|| Error::Usage("expected a subcommand. See csvslice --help".into()))?;
    let command = utf8(command)?;
    match command {
        "-h" | "--help" => return Ok(None),
        "select" | "filter" | "stats" | "to-jsonl" => {}
        _ => return Err(Error::Usage(format!("unknown subcommand {command:?}"))),
    }
    if matches!(args, [arg] if arg == "-h" || arg == "--help") {
        return Ok(None);
    }

    let mut args = args.iter().map(OsString::as_os_str);
    let mut columns = Vec::new();
    let mut column = None;
    let mut operator = None;
    let mut value = None;
    let mut delimiter = None;
    let mut path = None;

    while let Some(arg) = args.next() {
        let (slot, label) = match arg.to_str() {
            Some("--delimiter") => (&mut delimiter, "--delimiter"),
            Some("--column") if command == "filter" => (&mut column, "--column"),
            Some("--op") if command == "filter" => (&mut operator, "--op"),
            Some("--value") if command == "filter" => (&mut value, "--value"),
            Some("--column") if command == "select" => {
                columns.push(parse_column(required_text(args.next(), "--column")?)?);
                continue;
            }
            Some("--columns") if command == "select" => {
                for selector in required_text(args.next(), "--columns")?.split(',') {
                    columns.push(parse_column(selector)?);
                }
                continue;
            }
            Some("--") => {
                if let Some(file) = args.next() {
                    set_once(&mut path, file, "FILE")?;
                }
                if args.next().is_some() {
                    return Err(Error::Usage("expected at most one FILE".into()));
                }
                break;
            }
            _ if arg != "-" && arg.as_encoded_bytes().starts_with(b"-") => {
                return Err(Error::Usage(format!("unknown option {arg:?}")));
            }
            _ => {
                set_once(&mut path, arg, "FILE")?;
                continue;
            }
        };
        set_once(slot, required_text(args.next(), label)?, label)?;
    }

    let command = match command {
        "select" if columns.is_empty() => {
            return Err(Error::Usage("select requires --columns or --column".into()));
        }
        "select" => Command::Select(columns),
        "filter" => Command::Filter {
            column: parse_column(required(column, "--column")?)?,
            operator: parse_operator(required(operator, "--op")?)?,
            value: required(value, "--value")?,
        },
        "stats" => Command::Stats,
        "to-jsonl" => Command::ToJsonl,
        _ => return Err(Error::Usage(format!("unknown subcommand {command:?}"))),
    };

    let mut chars = delimiter.unwrap_or(",").chars();
    let delimiter = match (chars.next(), chars.next()) {
        (Some(ch), None) => ch,
        _ => return Err(Error::Usage("--delimiter requires one character".into())),
    };
    if matches!(delimiter, '"' | '\r' | '\n') {
        return Err(csvslice_core::Error::InvalidDelimiter(delimiter).into());
    }

    Ok(Some(Request {
        command,
        delimiter,
        path: path.unwrap_or_else(|| OsStr::new("-")),
    }))
}

fn utf8(arg: &OsStr) -> Result<&str, Error> {
    arg.to_str()
        .ok_or_else(|| Error::Usage("arguments must be valid UTF-8".into()))
}

fn required_text<'a>(value: Option<&'a OsStr>, label: &str) -> Result<&'a str, Error> {
    utf8(required(value, label)?)
}

fn required<T>(value: Option<T>, label: &str) -> Result<T, Error> {
    value.ok_or_else(|| Error::Usage(format!("missing value for {label}")))
}

fn set_once<T>(slot: &mut Option<T>, value: T, label: &str) -> Result<(), Error> {
    if slot.replace(value).is_some() {
        return Err(Error::Usage(format!("{label} can only be specified once")));
    }
    Ok(())
}

fn parse_column(value: &str) -> Result<Column<'_>, Error> {
    if let Some(name) = value.strip_prefix("name:") {
        return Ok(Column::Name(name));
    }
    if !value.is_empty() && value.bytes().all(|byte| byte.is_ascii_digit()) {
        return value
            .parse()
            .map(Column::Index)
            .map_err(|_| Error::Usage(format!("column index {value:?} is too large")));
    }
    Ok(Column::Name(value))
}

fn parse_operator(value: &str) -> Result<Operator, Error> {
    match value {
        "=" => Ok(Operator::Equal),
        "!=" => Ok(Operator::NotEqual),
        "contains" => Ok(Operator::Contains),
        ">" => Ok(Operator::GreaterThan),
        ">=" => Ok(Operator::GreaterOrEqual),
        "<" => Ok(Operator::LessThan),
        "<=" => Ok(Operator::LessOrEqual),
        _ => Err(Error::Usage(format!("unknown filter operator {value:?}"))),
    }
}

fn read_input(path: &OsStr) -> Result<String, Error> {
    let result = if path == "-" {
        let mut input = String::new();
        io::stdin().lock().read_to_string(&mut input).map(|_| input)
    } else {
        fs::read_to_string(path)
    };
    result.map_err(|source| Error::Input {
        path: path.to_owned(),
        source,
    })
}
