use std::mem;

use crate::{Csv, Error, ParseErrorKind, Position, Record};

#[derive(Clone, Copy, PartialEq, Eq)]
enum State {
    FieldStart,
    Unquoted,
    Quoted,
    AfterQuote,
}

pub(crate) fn parse(input: &str, delimiter: char) -> Result<Csv, Error> {
    if matches!(delimiter, '"' | '\r' | '\n') {
        return Err(Error::InvalidDelimiter(delimiter));
    }

    let input = input.strip_prefix('\u{feff}').unwrap_or(input);
    let mut records = Vec::new();
    let mut fields = Vec::new();
    let mut field = String::new();
    let mut state = State::FieldStart;
    let mut line = 1;
    let mut start_line = line;
    let mut chars = input.chars().peekable();

    while let Some(ch) = chars.next() {
        match (state, ch) {
            (State::Quoted, '"') => state = State::AfterQuote,
            (State::Quoted, ch) => {
                field.push(ch);
                if ch == '\n' {
                    line += 1;
                }
            }
            (State::AfterQuote, '"') => {
                field.push('"');
                state = State::Quoted;
            }
            (_, '\r' | '\n') => {
                if ch == '\r' && chars.next_if_eq(&'\n').is_none() {
                    let kind = if state == State::AfterQuote {
                        ParseErrorKind::CharacterAfterClosingQuote(ch)
                    } else {
                        ParseErrorKind::BareCarriageReturn
                    };
                    return Err(parse_error(kind, records.len() + 1, line));
                }
                fields.push(mem::take(&mut field));
                finish_record(&mut records, mem::take(&mut fields), start_line)?;
                line += 1;
                start_line = line;
                state = State::FieldStart;
            }
            (_, ch) if ch == delimiter => {
                fields.push(mem::take(&mut field));
                state = State::FieldStart;
            }
            (State::FieldStart, '"') => state = State::Quoted,
            (State::Unquoted, '"') => {
                return Err(parse_error(
                    ParseErrorKind::QuoteInUnquotedField,
                    records.len() + 1,
                    line,
                ));
            }
            (State::AfterQuote, ch) => {
                return Err(parse_error(
                    ParseErrorKind::CharacterAfterClosingQuote(ch),
                    records.len() + 1,
                    line,
                ));
            }
            (State::FieldStart | State::Unquoted, ch) => {
                field.push(ch);
                state = State::Unquoted;
            }
        }
    }

    if state == State::Quoted {
        return Err(parse_error(
            ParseErrorKind::UnterminatedQuotedField,
            records.len() + 1,
            line,
        ));
    }
    if state != State::FieldStart || !fields.is_empty() {
        fields.push(field);
        finish_record(&mut records, fields, start_line)?;
    }

    Ok(Csv { delimiter, records })
}

fn finish_record(records: &mut Vec<Record>, fields: Vec<String>, line: usize) -> Result<(), Error> {
    let record = records.len() + 1;
    if let Some(header) = records.first() {
        let expected = header.fields.len();
        let actual = fields.len();
        if actual != expected {
            return Err(parse_error(
                ParseErrorKind::WrongFieldCount { expected, actual },
                record,
                line,
            ));
        }
    }

    records.push(Record {
        fields,
        position: Position { record, line },
    });
    Ok(())
}

fn parse_error(kind: ParseErrorKind, record: usize, line: usize) -> Error {
    Error::Parse {
        kind,
        position: Position { record, line },
    }
}
