use std::error::Error as StdError;
use std::fmt;

/// The one-based record number and physical line number in the source CSV.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct Position {
    pub record: usize,
    pub line: usize,
}

impl fmt::Display for Position {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "record {}, line {}", self.record, self.line)
    }
}

/// The reason a record could not be parsed.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum ParseErrorKind {
    QuoteInUnquotedField,
    UnterminatedQuotedField,
    CharacterAfterClosingQuote(char),
    BareCarriageReturn,
    WrongFieldCount { expected: usize, actual: usize },
}

impl fmt::Display for ParseErrorKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::QuoteInUnquotedField => f.write_str("quote in an unquoted field"),
            Self::UnterminatedQuotedField => f.write_str("unterminated quoted field"),
            Self::CharacterAfterClosingQuote(ch) => {
                write!(f, "unexpected character {ch:?} after a closing quote")
            }
            Self::BareCarriageReturn => f.write_str("carriage return outside a quoted field"),
            Self::WrongFieldCount { expected, actual } => {
                write!(f, "expected {expected} fields, found {actual}")
            }
        }
    }
}

/// A failure to parse or transform CSV data.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Error {
    InvalidDelimiter(char),
    Parse {
        kind: ParseErrorKind,
        position: Position,
    },
    EmptySelection,
    UnknownColumn(String),
    ColumnOutOfBounds {
        index: usize,
        width: usize,
    },
    InvalidNumericOperand(String),
    InvalidNumericField {
        value: String,
        position: Position,
    },
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidDelimiter(ch) => write!(f, "invalid delimiter {ch:?}"),
            Self::Parse { kind, position } => write!(f, "{position}: {kind}"),
            Self::EmptySelection => f.write_str("select requires at least one column"),
            Self::UnknownColumn(name) => write!(f, "unknown header name {name:?}"),
            Self::ColumnOutOfBounds { index, width } => {
                write!(
                    f,
                    "column index {index} is outside the header width of {width}"
                )
            }
            Self::InvalidNumericOperand(value) => {
                write!(f, "filter operand {value:?} is not a finite number")
            }
            Self::InvalidNumericField { value, position } => {
                write!(f, "{position}: field {value:?} is not a finite number")
            }
        }
    }
}

impl StdError for Error {}
