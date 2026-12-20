pub(crate) fn write_csv_row<'a>(
    output: &mut String,
    fields: impl ExactSizeIterator<Item = &'a str>,
    delimiter: char,
) {
    let single_field = fields.len() == 1;
    for (index, field) in fields.enumerate() {
        if index != 0 {
            output.push(delimiter);
        }
        if (single_field && field.is_empty()) || field.contains([delimiter, '"', '\r', '\n']) {
            output.push('"');
            for ch in field.chars() {
                output.push(ch);
                if ch == '"' {
                    output.push('"');
                }
            }
            output.push('"');
        } else {
            output.push_str(field);
        }
    }
    output.push_str("\r\n");
}

pub(crate) fn write_json_row(output: &mut String, fields: &[String]) {
    output.push('[');
    for (index, field) in fields.iter().enumerate() {
        if index != 0 {
            output.push(',');
        }
        write_json_string(output, field);
    }
    output.push_str("]\n");
}

fn write_json_string(output: &mut String, value: &str) {
    const HEX: &[u8; 16] = b"0123456789abcdef";

    output.push('"');
    for ch in value.chars() {
        match ch {
            '"' => output.push_str("\\\""),
            '\\' => output.push_str("\\\\"),
            '\n' => output.push_str("\\n"),
            '\r' => output.push_str("\\r"),
            '\t' => output.push_str("\\t"),
            '\0'..='\u{1f}' => {
                let byte = ch as usize;
                output.push_str("\\u00");
                output.push(char::from(HEX[byte >> 4]));
                output.push(char::from(HEX[byte & 0x0f]));
            }
            _ => output.push(ch),
        }
    }
    output.push('"');
}
