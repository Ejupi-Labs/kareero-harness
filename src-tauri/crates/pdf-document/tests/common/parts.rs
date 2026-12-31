//! A file of the writer as its objects, so that a test can change one and put
//! the file together again.

// Each program of tests uses a part of this.
#![allow(dead_code)]

use pdf_document::{Answer, Direction, Document, Line, RegionalForm, Style, read, write};

pub const LAST_LINE: &[u8] = b"%pdf-document writer 1\n";

pub fn find(data: &[u8], what: &[u8]) -> Option<usize> {
    data.windows(what.len()).position(|at| at == what)
}

/// A file as its objects, each with its stream decompressed, so that a test can
/// change one and put the file together again.
#[derive(Clone)]
pub struct Parts {
    pub objects: Vec<(String, Option<Vec<u8>>)>,
    pub trailer: String,
}

impl Parts {
    pub fn of(bytes: &[u8]) -> Self {
        let mut rest = &bytes[find(bytes, b"1 0 obj").expect("objects")..];
        let mut objects = Vec::new();
        while !rest.starts_with(b"xref") {
            let start = find(rest, b"obj\n").expect("an object") + 4;
            let end = find(rest, b"endobj").expect("its end");
            let stream = find(&rest[..end], b"\nstream\n");
            let (head, stream, end) = match stream {
                None => (&rest[start..end - 1], None, end),
                Some(at) => {
                    let head = String::from_utf8_lossy(&rest[start..at]).into_owned();
                    let length: usize = head
                        .split("/Length ")
                        .nth(1)
                        .and_then(|after| after.split(['/', '>']).next())
                        .and_then(|digits| digits.trim().parse().ok())
                        .expect("a length");
                    let body = &rest[at + 8..at + 8 + length];
                    let body = if head.contains("/FlateDecode") {
                        miniz_oxide::inflate::decompress_to_vec_zlib(body).expect("a stream")
                    } else {
                        body.to_vec()
                    };
                    let after = at + 8 + length;
                    let end = after + find(&rest[after..], b"endobj").expect("its end");
                    (&rest[start..at], Some(body), end)
                }
            };
            objects.push((String::from_utf8(head.to_vec()).expect("text"), stream));
            rest = &rest[end + 7..];
        }
        let from = find(rest, b"trailer\n").expect("a trailer") + 8;
        let to = find(rest, b"\nstartxref").expect("its end");
        Self {
            objects,
            trailer: String::from_utf8(rest[from..to].to_vec()).expect("text"),
        }
    }

    pub fn bytes(&self) -> Vec<u8> {
        let mut bytes = b"%PDF-1.7\n%\x80\x80\x80\x80\n\n".to_vec();
        let mut places = Vec::new();
        for (number, (head, stream)) in self.objects.iter().enumerate() {
            places.push(bytes.len());
            bytes.extend(format!("{} 0 obj\n", number + 1).bytes());
            match stream {
                None => bytes.extend(head.bytes()),
                Some(body) => {
                    // A stream held decompressed goes back in as the writer
                    // writes it.
                    let body = if head.contains("/Filter/FlateDecode") {
                        &miniz_oxide::deflate::compress_to_vec_zlib(body, 6)
                    } else {
                        body
                    };
                    let mut head = head.clone();
                    let from = head.find("/Length ").expect("a length") + 8;
                    let to = from + head[from..].find(['/', '>']).expect("its end");
                    head.replace_range(from..to, &body.len().to_string());
                    bytes.extend(head.bytes());
                    bytes.extend(b"\nstream\n");
                    bytes.extend(body);
                    bytes.extend(b"\nendstream");
                }
            }
            bytes.extend(b"\nendobj\n");
        }
        let table = bytes.len();
        bytes.extend(format!("xref\n0 {}\n0000000000 65535 f\r\n", places.len() + 1).bytes());
        for place in places {
            bytes.extend(format!("{place:010} 00000 n\r\n").bytes());
        }
        bytes.extend(format!("trailer\n{}\nstartxref\n{table}\n%%EOF\n", self.trailer).bytes());
        bytes.extend(LAST_LINE);
        bytes
    }

    /// Put a stream in as these compressed bytes. The space tells `bytes` to
    /// leave them as they are.
    pub fn compressed(mut self, at: usize, data: Vec<u8>) -> Self {
        let head = &self.objects[at].0;
        let from = head.find("<<").expect("a dictionary") + 2;
        let mut head = head.replace("/Filter/FlateDecode", "");
        head.insert_str(from, "/Filter /FlateDecode");
        self.objects[at] = (head, Some(data));
        self
    }

    /// The number of the first object which holds `what`, in its head or stream.
    pub fn holding(&self, what: &str) -> usize {
        self.objects
            .iter()
            .position(|(head, stream)| {
                head.contains(what)
                    || stream
                        .as_ref()
                        .is_some_and(|body| find(body, what.as_bytes()).is_some())
            })
            .unwrap_or_else(|| panic!("no object holds {what}"))
    }

    pub fn head(mut self, holding: &str, from: &str, to: &str) -> Vec<u8> {
        let at = self.holding(holding);
        let head = &mut self.objects[at].0;
        assert!(head.contains(from), "{from} in {head}");
        *head = head.replacen(from, to, 1);
        self.bytes()
    }

    pub fn stream(mut self, holding: &str, from: &str, to: &str) -> Vec<u8> {
        let at = self.holding(holding);
        let body = self.objects[at].1.as_mut().expect("a stream");
        let found = find(body, from.as_bytes()).unwrap_or_else(|| panic!("no {from}"));
        body.splice(found..found + from.len(), to.bytes());
        self.bytes()
    }
}

pub fn refused(bytes: &[u8], reason: &str) {
    assert_eq!(read(bytes).map_err(|refusal| refusal.to_string()), {
        Err(format!("the PDF is refused: {reason}"))
    });
}

/// A document without a title, all of whose lines are body lines, and its
/// file.
pub fn written(language: &str, direction: Direction, lines: &[&str]) -> Vec<u8> {
    let document = Document {
        title: "Maria Rossi CV".into(),
        language: language.into(),
        regional_form: RegionalForm::from_language(language),
        letter: false,
        lines: lines
            .iter()
            .map(|&text| Line {
                style: Style::Body,
                direction,
                text: text.into(),
            })
            .collect(),
    };
    match write(crate::common::fonts(), &document) {
        Ok(Answer::Written { bytes, .. }) => {
            let found = read(&bytes).expect("read");
            let read: Vec<&str> = found.lines.iter().map(|line| line.text.as_str()).collect();
            assert_eq!(read, lines);
            bytes
        }
        other => panic!("{other:?}"),
    }
}

/// The same code `times` over as one string.
pub fn repeated_code(code: u16, times: usize) -> Vec<u8> {
    format!("<{}>Tj", format!("{code:04X}").repeat(times)).into_bytes()
}
