#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Options {
    pub draw_mat_mode: usize,
    pub use_builtin_nop: bool,
    pub log: bool,
}

impl Options {
    pub const fn defaults() -> Self {
        Self { draw_mat_mode: 2, use_builtin_nop: true, log: false }
    }
}

fn trim(mut value: &[u8]) -> &[u8] {
    while value.first().is_some_and(|b| matches!(*b, b' ' | b'\t' | b'\r' | b'\n')) {
        value = &value[1..];
    }
    while value.last().is_some_and(|b| matches!(*b, b' ' | b'\t' | b'\r' | b'\n')) {
        value = &value[..value.len() - 1];
    }
    value
}

fn eq_ignore_ascii_case(left: &[u8], right: &[u8]) -> bool {
    left.len() == right.len() && left.iter().zip(right).all(|(a, b)| a.eq_ignore_ascii_case(b))
}

fn uncomment(mut value: &[u8]) -> &[u8] {
    if let Some(index) = value.iter().position(|b| *b == b'#' || *b == b';') {
        value = &value[..index];
    }
    trim(value)
}

pub fn parse(input: &[u8]) -> Options {
    let mut options = Options::defaults();
    for (line_index, raw_line) in input.split(|&b| b == b'\n').enumerate() {
        let mut line = trim(raw_line);
        if line_index == 0 && line.starts_with(&[0xef, 0xbb, 0xbf]) {
            line = trim(&line[3..]);
        }
        if line.is_empty() || matches!(line[0], b'#' | b';' | b'[') || line.starts_with(b"//") {
            continue;
        }
        let Some(eq) = line.iter().position(|&b| b == b'=') else { continue; };
        let key = trim(&line[..eq]);
        let value = uncomment(&line[eq + 1..]);
        if eq_ignore_ascii_case(key, b"draw_mat_mode") {
            match value {
                b"0" => options.draw_mat_mode = 0,
                b"2" => options.draw_mat_mode = 2,
                b"4" => options.draw_mat_mode = 4,
                _ => {}
            }
        } else if eq_ignore_ascii_case(key, b"use_builtin_nop") {
            match value {
                b"0" => options.use_builtin_nop = false,
                b"1" => options.use_builtin_nop = true,
                _ => {}
            }
        } else if eq_ignore_ascii_case(key, b"log") {
            match value {
                b"0" => options.log = false,
                b"1" => options.log = true,
                _ => {}
            }
        }
    }
    options
}
