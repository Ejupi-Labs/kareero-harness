//! The objects of a PDF in the one form the writer produces: numbered from 1
//! and following one another, with a table of their places after them. Nothing
//! is repaired or guessed, a value nests only so deep, and a stream states its
//! length as a plain number.

use std::collections::BTreeMap;

/// Arrays and dictionaries inside one another.
const DEEPEST: usize = 16;
const MOST_OBJECTS: usize = 100_000;
/// The longest number of the writer, and the most digits which count in it.
const LONGEST_NUMBER: usize = 17;
const MOST_DIGITS: usize = 10;

/// Why something is not what the writer writes.
pub(crate) type Wrong = &'static str;

#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Value {
    Null,
    Bool(bool),
    /// A number written with digits only, and a sign. Other programs ask for
    /// such a one where a whole number stands.
    Number(f64),
    /// A number written with a decimal point.
    Decimal(f64),
    Name(Vec<u8>),
    Text(Vec<u8>),
    Array(Vec<Value>),
    Dict(Dict),
    Reference(usize),
}

pub(crate) type Dict = BTreeMap<Vec<u8>, Value>;

pub(crate) struct Object<'a> {
    pub value: Value,
    /// The bytes of a stream as they stand in the file.
    pub stream: Option<&'a [u8]>,
}

pub(crate) struct Parser<'a> {
    data: &'a [u8],
    at: usize,
}

fn is_space(byte: u8) -> bool {
    matches!(byte, 0 | b'\t' | b'\n' | 12 | b'\r' | b' ')
}

fn is_regular(byte: u8) -> bool {
    !is_space(byte) && !b"()<>[]{}/%".contains(&byte)
}

impl<'a> Parser<'a> {
    pub fn new(data: &'a [u8]) -> Self {
        Self { data, at: 0 }
    }

    fn peek(&self) -> Option<u8> {
        self.data.get(self.at).copied()
    }

    fn rest(&self) -> &'a [u8] {
        self.data.get(self.at..).unwrap_or_default()
    }

    fn skip_space(&mut self) {
        while self.peek().is_some_and(is_space) {
            self.at += 1;
        }
    }

    fn take(&mut self, expected: &[u8]) -> bool {
        let found = self.rest().starts_with(expected);
        if found {
            self.at += expected.len();
        }
        found
    }

    /// A run of regular characters: a number or a keyword.
    fn word(&mut self) -> &'a [u8] {
        let from = self.at;
        while self.peek().is_some_and(is_regular) {
            self.at += 1;
        }
        self.data.get(from..self.at).unwrap_or_default()
    }

    fn keyword(&mut self, expected: &[u8]) -> Result<(), Wrong> {
        self.skip_space();
        if self.word() == expected {
            Ok(())
        } else {
            Err("a word of the file is missing")
        }
    }

    fn whole(&mut self) -> Result<usize, Wrong> {
        self.skip_space();
        let word = self.word();
        if word.is_empty() || word.len() > 10 || !word.iter().all(u8::is_ascii_digit) {
            return Err("a whole number is expected");
        }
        std::str::from_utf8(word)
            .ok()
            .and_then(|word| word.parse().ok())
            .ok_or("a whole number is expected")
    }

    /// The next value of a content stream, or the operator which stands there.
    /// `None` at the end.
    pub fn operand_or_operator(&mut self) -> Result<Option<Result<Value, &'a [u8]>>, Wrong> {
        self.skip_space();
        let Some(first) = self.peek() else {
            return Ok(None);
        };
        if is_regular(first) && !b"+-.0123456789".contains(&first) {
            return Ok(Some(Err(self.word())));
        }
        Ok(Some(Ok(self.value(0, false)?)))
    }

    /// One value. `references` says whether `1 0 R` can stand here, which it
    /// can in the objects of the file and not in a content stream.
    fn value(&mut self, depth: usize, references: bool) -> Result<Value, Wrong> {
        if depth > DEEPEST {
            return Err("values nest too deep");
        }
        self.skip_space();
        // A content stream decompresses to much more than the file holds, and
        // the writer puts no list or dictionary inside another one there.
        let nested = !references && depth > 0;
        if nested && (self.rest().starts_with(b"<<") || self.rest().starts_with(b"[")) {
            return Err("a page holds a list inside another");
        }
        if self.take(b"<<") {
            let mut dict = Dict::new();
            loop {
                self.skip_space();
                if self.take(b">>") {
                    return Ok(Value::Dict(dict));
                }
                if !self.take(b"/") {
                    return Err("a key is expected");
                }
                let key = self.name()?;
                let value = self.value(depth + 1, references)?;
                if dict.insert(key, value).is_some() {
                    return Err("a key stands twice");
                }
            }
        }
        if self.take(b"[") {
            let mut array = Vec::new();
            loop {
                self.skip_space();
                if self.take(b"]") {
                    return Ok(Value::Array(array));
                }
                array.push(self.value(depth + 1, references)?);
            }
        }
        if self.take(b"/") {
            return self.name().map(Value::Name);
        }
        if self.take(b"(") {
            return self.literal().map(Value::Text);
        }
        if self.take(b"<") {
            return self.hexadecimal().map(Value::Text);
        }
        match self.word() {
            b"true" => Ok(Value::Bool(true)),
            b"false" => Ok(Value::Bool(false)),
            b"null" => Ok(Value::Null),
            word => {
                if word.is_empty() || !word.iter().all(|byte| b"+-.0123456789".contains(byte)) {
                    return Err("a value is expected");
                }
                let digits = word
                    .iter()
                    .filter(|byte| byte.is_ascii_digit())
                    .skip_while(|&&digit| digit == b'0')
                    .count();
                if word.len() > LONGEST_NUMBER || digits > MOST_DIGITS || word.contains(&b'+') {
                    return Err("a number is not written as the writer writes it");
                }
                if references && word.iter().all(u8::is_ascii_digit) {
                    let after = self.at;
                    if self.whole() == Ok(0) && self.keyword(b"R").is_ok() {
                        return std::str::from_utf8(word)
                            .ok()
                            .and_then(|word| word.parse().ok())
                            .map(Value::Reference)
                            .ok_or("a reference cannot be read");
                    }
                    self.at = after;
                }
                std::str::from_utf8(word)
                    .ok()
                    .and_then(|word| word.parse::<f64>().ok())
                    .filter(|number| number.is_finite())
                    .map(if word.contains(&b'.') {
                        Value::Decimal
                    } else {
                        Value::Number
                    })
                    .ok_or("a number cannot be read")
            }
        }
    }

    /// A name, after its slash. Other readers take `#` and two digits for one
    /// character, so that two names which look different can be one to them. The
    /// writer writes no such name.
    fn name(&mut self) -> Result<Vec<u8>, Wrong> {
        let name = self.word();
        if name.contains(&b'#') {
            return Err("a name is written with codes");
        }
        Ok(name.to_vec())
    }

    /// A string in parentheses, after the first one.
    fn literal(&mut self) -> Result<Vec<u8>, Wrong> {
        let mut text = Vec::new();
        let mut open = 0_usize;
        loop {
            let byte = self.peek().ok_or("a string does not end")?;
            self.at += 1;
            match byte {
                b'(' => open += 1,
                b')' if open == 0 => return Ok(text),
                b')' => open -= 1,
                b'\\' => {
                    let escaped = self.peek().ok_or("a string does not end")?;
                    self.at += 1;
                    text.push(match escaped {
                        b'n' => b'\n',
                        b'r' => b'\r',
                        b't' => b'\t',
                        b'b' => 8,
                        b'f' => 12,
                        b'(' | b')' | b'\\' => escaped,
                        b'0'..=b'7' => {
                            let mut code = u32::from(escaped - b'0');
                            for _ in 0..2 {
                                let Some(digit @ b'0'..=b'7') = self.peek() else {
                                    break;
                                };
                                self.at += 1;
                                code = code * 8 + u32::from(digit - b'0');
                            }
                            u8::try_from(code).map_err(|_| "a string has a code too large")?
                        }
                        _ => return Err("a string has an unknown escape"),
                    });
                    continue;
                }
                // Other programs read a bare line end as another byte.
                0..b' ' | 0x7f.. => return Err("a string holds a byte which is not escaped"),
                _ => {}
            }
            text.push(byte);
        }
    }

    /// A string in angle brackets, after the first one.
    fn hexadecimal(&mut self) -> Result<Vec<u8>, Wrong> {
        let from = self.at;
        while self.peek().is_some_and(|byte| byte != b'>') {
            self.at += 1;
        }
        let digits = self.data.get(from..self.at).unwrap_or_default();
        if !self.take(b">") {
            return Err("a string does not end");
        }
        bytes_of_hex(digits).ok_or("a string is not hexadecimal")
    }
}

pub(crate) fn bytes_of_hex(digits: &[u8]) -> Option<Vec<u8>> {
    if !digits.len().is_multiple_of(2) {
        return None;
    }
    digits
        .chunks_exact(2)
        .map(|pair| {
            let high = char::from(*pair.first()?).to_digit(16)?;
            let low = char::from(*pair.get(1)?).to_digit(16)?;
            u8::try_from(high * 16 + low).ok()
        })
        .collect()
}

/// Every object and the trailer of a file which starts with `head` and ends
/// with `tail`.
pub(crate) fn file<'a>(
    data: &'a [u8],
    head: &[u8],
    tail: &[u8],
) -> Result<(Vec<Object<'a>>, Dict), Wrong> {
    let mut parser = Parser::new(data);
    if !parser.take(head) {
        return Err("the file does not start as it should");
    }
    let mut objects = Vec::new();
    let mut places = Vec::new();
    // Between the objects stands the line end of the writer and nothing else.
    // Bytes which nothing here reads could be an object to another program.
    while !parser.rest().starts_with(b"xref\n") {
        if objects.len() >= MOST_OBJECTS {
            return Err("too many objects");
        }
        places.push(parser.at);
        if !parser.take(format!("{} 0 obj\n", places.len()).as_bytes()) {
            return Err("the objects do not follow one another");
        }
        let value = parser.value(0, true)?;
        let stream = if parser.take(b"\nstream\n") {
            let Value::Dict(dict) = &value else {
                return Err("a stream has no dictionary");
            };
            let Some(&Value::Number(length)) = dict.get(b"Length".as_slice()) else {
                return Err("a stream does not state its length");
            };
            if length < 0.0 || length.fract() != 0.0 || length > data.len() as f64 {
                return Err("a stream states a wrong length");
            }
            let bytes = parser
                .rest()
                .get(..length as usize)
                .ok_or("a stream states a wrong length")?;
            parser.at += bytes.len();
            if !parser.take(b"\nendstream") {
                return Err("a stream states a wrong length");
            }
            Some(bytes)
        } else {
            None
        };
        if !parser.take(b"\nendobj\n") {
            return Err("the objects do not follow one another");
        }
        objects.push(Object { value, stream });
    }
    // The table of places to the letter: other programs cut it into records of
    // 20 bytes.
    let table = parser.at;
    let mut expected = format!("xref\n0 {}\n0000000000 65535 f\r\n", places.len() + 1);
    for place in places {
        expected.push_str(&format!("{place:010} 00000 n\r\n"));
    }
    expected.push_str("trailer\n");
    if !parser.take(expected.as_bytes()) {
        return Err("the table of places is wrong");
    }
    let Value::Dict(trailer) = parser.value(0, true)? else {
        return Err("the trailer is not a dictionary");
    };
    let end = format!("\nstartxref\n{table}\n");
    if !parser.take(end.as_bytes()) || parser.rest() != tail {
        return Err("the file does not end as it should");
    }
    Ok((objects, trailer))
}

#[cfg(test)]
mod tests {
    use super::{Parser, Value, file};

    fn value(text: &[u8]) -> Result<Value, super::Wrong> {
        Parser::new(text).value(0, true)
    }

    #[test]
    fn a_value_nests_only_so_deep() {
        let deep = |many: usize| [b"[".repeat(many), b"]".repeat(many)].concat();
        assert!(value(&deep(17)).is_ok());
        assert_eq!(value(&deep(18)), Err("values nest too deep"));
        assert!(value(&b"<</A".repeat(100_000)).is_err());
        assert!(value(&b"[".repeat(1_000_000)).is_err());
    }

    #[test]
    fn a_stream_length_is_a_plain_number_inside_the_file() {
        for length in ["1 0 R", "-1", "99999999999", "1.5", "4"] {
            let body =
                format!("1 0 obj\n<</Length {length}>>\nstream\nabc\nendstream\nendobj\nxref\n");
            let data = [b"H\n".as_slice(), body.as_bytes()].concat();
            assert!(file(&data, b"H\n", b"").is_err(), "{length}");
        }
    }

    #[test]
    fn broken_values_are_errors() {
        for text in [
            "(",
            "(\\",
            "(\\9)",
            "<0",
            "<<",
            "<</A 1/A 2>>",
            "[",
            "/A%",
            "%",
            "1e9",
            "+1",
            "0.000000000000000001",
            "12345678901",
            // Other programs read these two as a line feed.
            "(a\rb)",
            "(a\r\nb)",
            "nan",
            "",
        ] {
            let found = value(text.as_bytes());
            assert!(found.is_err() || text == "/A%", "{text:?}: {found:?}");
        }
    }
}
