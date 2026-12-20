//! Parse, project, filter, and summarize UTF-8 CSV.

mod error;
mod output;
mod parser;

use output::{write_csv_row, write_json_row};

pub use error::{Error, ParseErrorKind, Position};

/// A column addressed by an exact header name or a one-based index.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Column<'a> {
    Name(&'a str),
    Index(usize),
}

/// A comparison between a data field and a supplied value.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Operator {
    Equal,
    NotEqual,
    Contains,
    GreaterThan,
    GreaterOrEqual,
    LessThan,
    LessOrEqual,
}

/// Counts derived from the header and data records of a CSV document.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct Stats {
    /// Data records, excluding the header.
    pub rows: usize,
    /// Fields in the header, or zero for empty input.
    pub columns: usize,
    /// Fields in all data records.
    pub fields: usize,
    /// Data fields with an empty decoded value.
    pub empty_fields: usize,
}

#[derive(Debug)]
struct Record {
    fields: Vec<String>,
    position: Position,
}

/// A parsed CSV document whose first record, if present, is the header.
#[derive(Debug)]
pub struct Csv {
    delimiter: char,
    records: Vec<Record>,
}

impl Csv {
    /// Parses LF or CRLF record endings and preserves quoted field contents.
    /// An optional leading UTF-8 byte-order mark is skipped.
    ///
    /// # Errors
    ///
    /// Returns an error for a quote or line break used as the delimiter, invalid
    /// CSV syntax, or a data record whose width differs from the header.
    ///
    /// # Examples
    ///
    /// ```
    /// use csvslice_core::{Column, Csv};
    ///
    /// let csv = Csv::parse("id;note\n1;\"red;green\"\n", ';')?;
    /// assert_eq!(
    ///     csv.select(&[Column::Name("note"), Column::Index(1)])?,
    ///     "note;id\r\n\"red;green\";1\r\n"
    /// );
    /// # Ok::<(), csvslice_core::Error>(())
    /// ```
    pub fn parse(input: &str, delimiter: char) -> Result<Self, Error> {
        parser::parse(input, delimiter)
    }

    /// Returns decoded records in input order, including the header if present.
    pub fn records(&self) -> impl ExactSizeIterator<Item = &[String]> {
        self.records.iter().map(|record| record.fields.as_slice())
    }

    /// Serializes the header and data projected onto the requested columns.
    ///
    /// # Errors
    ///
    /// Returns an error if the selection is empty or a column is absent from
    /// the header. An exact name shared by multiple columns uses the first.
    pub fn select(&self, columns: &[Column<'_>]) -> Result<String, Error> {
        if columns.is_empty() {
            return Err(Error::EmptySelection);
        }
        let indices = columns
            .iter()
            .map(|&column| self.column_index(column))
            .collect::<Result<Vec<_>, _>>()?;

        let mut output = String::new();
        for fields in self.records() {
            let selected = indices.iter().map(|&index| fields[index].as_str());
            write_csv_row(&mut output, selected, self.delimiter);
        }
        Ok(output)
    }

    /// Serializes the header followed by the data records that match a predicate.
    ///
    /// # Errors
    ///
    /// Returns an error if the column is absent from the header, or if a numeric
    /// predicate encounters an operand that cannot be parsed as a finite f64.
    pub fn filter(
        &self,
        column: Column<'_>,
        operator: Operator,
        value: &str,
    ) -> Result<String, Error> {
        let index = self.column_index(column)?;
        let predicate = Predicate::new(operator, value)?;
        let mut output = String::new();

        if let Some((header, rows)) = self.records.split_first() {
            write_csv_row(
                &mut output,
                header.fields.iter().map(String::as_str),
                self.delimiter,
            );
            for row in rows {
                if predicate.matches(&row.fields[index], row.position)? {
                    write_csv_row(
                        &mut output,
                        row.fields.iter().map(String::as_str),
                        self.delimiter,
                    );
                }
            }
        }
        Ok(output)
    }

    /// Calculates record and field counts, excluding the header from data counts.
    pub fn stats(&self) -> Stats {
        let mut records = self.records();
        let columns = records.next().map_or(0, <[String]>::len);
        let rows = records.len();
        let empty_fields = records.flatten().filter(|field| field.is_empty()).count();
        Stats {
            rows,
            columns,
            fields: rows * columns,
            empty_fields,
        }
    }

    /// Serializes each data record as one LF-terminated JSON array of strings.
    pub fn to_jsonl(&self) -> String {
        let mut output = String::new();
        for fields in self.records().skip(1) {
            write_json_row(&mut output, fields);
        }
        output
    }

    fn column_index(&self, column: Column<'_>) -> Result<usize, Error> {
        let header = self.records().next().unwrap_or_default();
        match column {
            Column::Name(name) => header
                .iter()
                .position(|field| field == name)
                .ok_or_else(|| Error::UnknownColumn(name.to_owned())),
            Column::Index(index) => index
                .checked_sub(1)
                .filter(|&offset| offset < header.len())
                .ok_or(Error::ColumnOutOfBounds {
                    index,
                    width: header.len(),
                }),
        }
    }
}

enum Predicate<'a> {
    Equal(&'a str),
    NotEqual(&'a str),
    Contains(&'a str),
    Numeric {
        operand: f64,
        compare: fn(f64, f64) -> bool,
    },
}

impl<'a> Predicate<'a> {
    fn new(operator: Operator, value: &'a str) -> Result<Self, Error> {
        match operator {
            Operator::Equal => Ok(Self::Equal(value)),
            Operator::NotEqual => Ok(Self::NotEqual(value)),
            Operator::Contains => Ok(Self::Contains(value)),
            Operator::GreaterThan => Self::numeric(value, |left, right| left > right),
            Operator::GreaterOrEqual => Self::numeric(value, |left, right| left >= right),
            Operator::LessThan => Self::numeric(value, |left, right| left < right),
            Operator::LessOrEqual => Self::numeric(value, |left, right| left <= right),
        }
    }

    fn numeric(value: &str, compare: fn(f64, f64) -> bool) -> Result<Self, Error> {
        let operand =
            finite_number(value).ok_or_else(|| Error::InvalidNumericOperand(value.to_owned()))?;
        Ok(Self::Numeric { operand, compare })
    }

    fn matches(&self, field: &str, position: Position) -> Result<bool, Error> {
        match *self {
            Self::Equal(value) => Ok(field == value),
            Self::NotEqual(value) => Ok(field != value),
            Self::Contains(value) => Ok(field.contains(value)),
            Self::Numeric { operand, compare } => {
                let number = finite_number(field).ok_or_else(|| Error::InvalidNumericField {
                    value: field.to_owned(),
                    position,
                })?;
                Ok(compare(number, operand))
            }
        }
    }
}

fn finite_number(value: &str) -> Option<f64> {
    value
        .parse::<f64>()
        .ok()
        .filter(|number| number.is_finite())
}

#[cfg(test)]
mod tests;
