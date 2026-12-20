use super::*;

#[test]
fn parses_custom_delimiter_and_preserves_quoted_contents() {
    let input =
        "id;note;tail\r\n1;\"comma, semicolon; and \"\"quotes\"\"\r\nCRLF\nLF\";\n2;plain;last";
    let csv = Csv::parse(input, ';').unwrap();
    let rows = csv.records().collect::<Vec<_>>();

    assert_eq!(
        rows,
        [
            ["id", "note", "tail"],
            ["1", "comma, semicolon; and \"quotes\"\r\nCRLF\nLF", ""],
            ["2", "plain", "last"],
        ]
    );
}

#[test]
fn parses_headers_after_a_leading_bom() {
    for input in ["\u{feff}\"id\",name\n1,Ada\n", "\u{feff}id,name\n1,Ada\n"] {
        let csv = Csv::parse(input, ',').unwrap();
        assert_eq!(csv.select(&[Column::Name("id")]).unwrap(), "id\r\n1\r\n");
    }
}

#[test]
fn preserves_bom_characters_after_the_first_input_character() {
    let csv = Csv::parse("\u{feff}\u{feff}id,\"\u{feff}name\"\n\u{feff}1,Ada\n", ',').unwrap();

    assert_eq!(
        csv.records().collect::<Vec<_>>(),
        [["\u{feff}id", "\u{feff}name"], ["\u{feff}1", "Ada"]]
    );
}

#[test]
fn keeps_empty_fields_and_records_without_adding_a_record_at_eof() {
    let csv = Csv::parse("header\r\n\n\"\"\r\n\"\"\"\"", ',').unwrap();
    assert_eq!(
        csv.records().collect::<Vec<_>>(),
        [["header"], [""], [""], ["\""]]
    );

    let csv = Csv::parse("a,b,\n1,2,", ',').unwrap();
    assert_eq!(
        csv.records().collect::<Vec<_>>(),
        [["a", "b", ""], ["1", "2", ""]]
    );

    for input in ["", "\u{feff}"] {
        let csv = Csv::parse(input, ',').unwrap();
        assert_eq!(csv.records().len(), 0);
    }
}

#[test]
fn reports_malformed_records_at_the_physical_line_of_the_error() {
    let prefix = "a,b\r\n1,\"first\nsecond\"\r\n";
    let cases = [
        ("2,ab\"c\n3,ok\n", ParseErrorKind::QuoteInUnquotedField, 4),
        (
            "2,\"first\r\nsecond",
            ParseErrorKind::UnterminatedQuotedField,
            5,
        ),
        (
            "2,\"first\nsecond\"x\n3,ok\n",
            ParseErrorKind::CharacterAfterClosingQuote('x'),
            5,
        ),
        (
            "2,\"value\" \r\n",
            ParseErrorKind::CharacterAfterClosingQuote(' '),
            4,
        ),
        ("2,ab\rc\n", ParseErrorKind::BareCarriageReturn, 4),
        (
            "2\n3,ok\n",
            ParseErrorKind::WrongFieldCount {
                expected: 2,
                actual: 1,
            },
            4,
        ),
        (
            "2,ab,c\n3,ok\n",
            ParseErrorKind::WrongFieldCount {
                expected: 2,
                actual: 3,
            },
            4,
        ),
    ];

    for (suffix, kind, line) in cases {
        let result = Csv::parse(&format!("{prefix}{suffix}"), ',');
        assert_eq!(
            result.unwrap_err(),
            Error::Parse {
                kind,
                position: Position { record: 3, line },
            },
            "input suffix {suffix:?}"
        );
    }
}

#[test]
fn projects_rows_by_name_and_one_based_index_without_changing_values() {
    let csv = Csv::parse(
        "id,note,keep\n1,\"a,b\r\n\"\"yes\"\"\",x\n2,\"end\n\",y",
        ',',
    )
    .unwrap();
    let expected = "note,id\r\n\"a,b\r\n\"\"yes\"\"\",1\r\n\"end\n\",2\r\n";

    assert_eq!(
        csv.select(&[Column::Name("note"), Column::Name("id")])
            .unwrap(),
        expected
    );
    assert_eq!(
        csv.select(&[Column::Index(2), Column::Index(1)]).unwrap(),
        expected
    );
}

#[test]
fn rejects_invalid_columns_before_projection() {
    let csv = Csv::parse("id,note\n1,hello", ',').unwrap();
    assert_eq!(
        csv.select(&[Column::Index(1), Column::Name("missing")]),
        Err(Error::UnknownColumn("missing".into()))
    );
    for index in [0, 3, usize::MAX] {
        assert_eq!(
            csv.select(&[Column::Index(index)]),
            Err(Error::ColumnOutOfBounds { index, width: 2 }),
        );
    }
    assert_eq!(csv.select(&[]), Err(Error::EmptySelection));
}

#[test]
fn quotes_a_single_empty_field_to_keep_the_record_explicit() {
    let csv = Csv::parse("id,name\n1,\n2,\n", ',').unwrap();
    assert_eq!(
        csv.select(&[Column::Name("name")]).unwrap(),
        "name\r\n\"\"\r\n\"\"\r\n"
    );
}

#[test]
fn applies_all_filter_operators_and_always_serializes_the_header() {
    let csv = Csv::parse("name,value\nred,2\nredwood,10\nblue,3\nscarlet,01", ',').unwrap();
    let header = "name,value\r\n";
    let cases = [
        (Column::Name("name"), Operator::Equal, "red", "red,2\r\n"),
        (
            Column::Index(1),
            Operator::NotEqual,
            "red",
            "redwood,10\r\nblue,3\r\nscarlet,01\r\n",
        ),
        (
            Column::Name("name"),
            Operator::Contains,
            "ed",
            "red,2\r\nredwood,10\r\n",
        ),
        (
            Column::Index(2),
            Operator::GreaterThan,
            "2",
            "redwood,10\r\nblue,3\r\n",
        ),
        (
            Column::Index(2),
            Operator::GreaterOrEqual,
            "2",
            "red,2\r\nredwood,10\r\nblue,3\r\n",
        ),
        (Column::Index(2), Operator::LessThan, "2", "scarlet,01\r\n"),
        (
            Column::Index(2),
            Operator::LessOrEqual,
            "2",
            "red,2\r\nscarlet,01\r\n",
        ),
        (Column::Index(2), Operator::Equal, "1", ""),
    ];
    for (column, operator, value, rows) in cases {
        assert_eq!(
            csv.filter(column, operator, value).unwrap(),
            format!("{header}{rows}"),
            "{operator:?} {value:?}"
        );
    }
}

#[test]
fn rejects_invalid_numbers_in_either_operand() {
    let csv = Csv::parse("value,note\n4,ok\nbad,\"line one\r\nline two\"", ',').unwrap();
    for operand in ["bad", " 2", "NaN", "inf", "1e999"] {
        assert_eq!(
            csv.filter(Column::Index(1), Operator::GreaterThan, operand),
            Err(Error::InvalidNumericOperand(operand.into()))
        );
    }
    assert_eq!(
        csv.filter(Column::Index(1), Operator::GreaterThan, "2"),
        Err(Error::InvalidNumericField {
            value: "bad".into(),
            position: Position { record: 3, line: 3 },
        })
    );

    let csv = Csv::parse("value\n", ',').unwrap();
    assert_eq!(
        csv.filter(Column::Index(1), Operator::LessThan, "no"),
        Err(Error::InvalidNumericOperand("no".into()))
    );
}

#[test]
fn numeric_filters_follow_f64_ordering_at_representation_boundaries() {
    let cases = [
        (
            Operator::GreaterOrEqual,
            "1.7976931348623157e308",
            "-1.7976931348623157e308\n1.7976931348623157e308\n",
            "1.7976931348623157e308\r\n",
        ),
        (
            Operator::LessThan,
            "-0",
            "-5e-324\n-1e-400\n-0\n0\n5e-324\n",
            "-5e-324\r\n",
        ),
        (
            Operator::GreaterThan,
            "9007199254740992",
            "9007199254740992\n9007199254740993\n9007199254740994\n",
            "9007199254740994\r\n",
        ),
    ];
    for (operator, operand, rows, expected) in cases {
        let csv = Csv::parse(&format!("value\n{rows}"), ',').unwrap();
        assert_eq!(
            csv.filter(Column::Index(1), operator, operand).unwrap(),
            format!("value\r\n{expected}"),
            "{operator:?} {operand}"
        );
    }
}
