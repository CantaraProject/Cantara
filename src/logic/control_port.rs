//! What a control port of a test speaks: one line of HTTP asked, one answer.
//!
//! Shared by [`crate::logic::harness`] and [`crate::logic::stress`], and in no
//! released Cantara — see the former for why.

use std::collections::HashMap;
use std::io::{BufRead, BufReader, Write};
use std::net::TcpStream;

/// The request line, or nothing if the client said nothing usable.
pub(super) fn first_line(stream: &TcpStream) -> Option<String> {
    let mut reader = BufReader::new(stream);
    let mut line = String::new();
    reader.read_line(&mut line).ok()?;
    Some(line)
}

/// `a=1&b=2` as a map, with the percent-encoding undone.
pub(super) fn parameters(query: &str) -> HashMap<String, String> {
    query
        .split('&')
        .filter(|pair| !pair.is_empty())
        .filter_map(|pair| pair.split_once('='))
        .map(|(key, value)| (key.to_string(), unescape(value)))
        .collect()
}

/// Percent-decoding, and `+` for a space.
///
/// Enough for the names this takes — "slide list", "pdf page" — which is all
/// that reaches it.
fn unescape(value: &str) -> String {
    let bytes = value.as_bytes();
    let mut out = String::with_capacity(value.len());
    let mut index = 0;

    while index < bytes.len() {
        match bytes[index] {
            b'+' => {
                out.push(' ');
                index += 1;
            }
            b'%' if index + 2 < bytes.len() => {
                match u8::from_str_radix(&value[index + 1..index + 3], 16) {
                    Ok(byte) => {
                        out.push(byte as char);
                        index += 3;
                    }
                    Err(_) => {
                        out.push('%');
                        index += 1;
                    }
                }
            }
            byte => {
                out.push(byte as char);
                index += 1;
            }
        }
    }

    out
}

/// Writes an answer, and does not mind if the client has already gone.
pub(super) fn answer(stream: &mut TcpStream, status: u16, body: &str) {
    let _ = write!(
        stream,
        "HTTP/1.1 {status} OK\r\n\
         Content-Type: text/plain; charset=utf-8\r\n\
         Content-Length: {}\r\n\
         Access-Control-Allow-Origin: *\r\n\
         Connection: close\r\n\r\n{body}",
        body.len()
    );
    let _ = stream.flush();
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The control parameters are read the way a browser writes them.
    #[test]
    fn a_control_request_is_read_as_it_is_sent() {
        let read = parameters("service=pdf+page&widgets=yes");

        assert_eq!(read.get("service").map(String::as_str), Some("pdf page"));
        assert_eq!(read.get("widgets").map(String::as_str), Some("yes"));

        assert_eq!(unescape("slide%20list"), "slide list");
        assert_eq!(unescape("two+languages"), "two languages");
        // A stray `%` is a stray `%`, not a panic. Nothing legitimate sends
        // one, which is exactly why it should be the thing that arrives.
        assert_eq!(unescape("100%"), "100%");
        assert_eq!(unescape("%zz"), "%zz");
    }
}
