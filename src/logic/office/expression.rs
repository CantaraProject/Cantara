//! The little formulas an animation is written in.
//!
//! PowerPoint and LibreOffice do not say "fly in from below"; they say that
//! the vertical position goes from `1+#ppt_h/2` to `#ppt_y`. Both programs use
//! the same small language, with other names for the same four numbers, and
//! this evaluates it.

/// What the names in a formula stand for. Everything is a share of the slide,
/// and the position is that of the shape's centre.
#[derive(Clone, Copy, Debug, Default)]
pub struct Variables {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
    /// `$`: the value a formula is applied to.
    pub value: f64,
}

/// How deeply brackets may be nested. A file may hold anything; this keeps it
/// from exhausting the stack.
const MAX_DEPTH: usize = 32;

/// The value of `formula`, or `None` for one that cannot be read.
pub fn evaluate(formula: &str, variables: &Variables) -> Option<f64> {
    let mut parser = Parser {
        rest: formula.trim(),
        variables,
        depth: 0,
    };
    let value = parser.sum()?;
    parser.skip_space();
    (parser.rest.is_empty() && value.is_finite()).then_some(value)
}

struct Parser<'a> {
    rest: &'a str,
    variables: &'a Variables,
    depth: usize,
}

impl Parser<'_> {
    fn skip_space(&mut self) {
        self.rest = self.rest.trim_start();
    }

    fn take(&mut self, wanted: char) -> bool {
        self.skip_space();
        match self.rest.strip_prefix(wanted) {
            Some(rest) => {
                self.rest = rest;
                true
            }
            None => false,
        }
    }

    fn sum(&mut self) -> Option<f64> {
        let mut value = self.product()?;
        loop {
            if self.take('+') {
                value += self.product()?;
            } else if self.take('-') {
                value -= self.product()?;
            } else {
                return Some(value);
            }
        }
    }

    fn product(&mut self) -> Option<f64> {
        let mut value = self.power()?;
        loop {
            if self.take('*') {
                value *= self.power()?;
            } else if self.take('/') {
                value /= self.power()?;
            } else {
                return Some(value);
            }
        }
    }

    fn power(&mut self) -> Option<f64> {
        let base = self.factor()?;
        if self.take('^') {
            Some(base.powf(self.factor()?))
        } else {
            Some(base)
        }
    }

    fn factor(&mut self) -> Option<f64> {
        self.depth += 1;
        if self.depth > MAX_DEPTH {
            return None;
        }
        let value = self.unnested_factor();
        self.depth -= 1;
        value
    }

    fn unnested_factor(&mut self) -> Option<f64> {
        if self.take('-') {
            return self.factor().map(|value| -value);
        }
        if self.take('+') {
            return self.factor();
        }
        if self.take('(') {
            let value = self.sum()?;
            return self.take(')').then_some(value);
        }
        if self.take('$') {
            return Some(self.variables.value);
        }
        self.skip_space();
        let first = self.rest.chars().next()?;
        if first.is_ascii_digit() || first == '.' {
            return self.number();
        }
        self.name()
    }

    fn number(&mut self) -> Option<f64> {
        let bytes = self.rest.as_bytes();
        let mut end = 0;
        while end < bytes.len() {
            let exponent_sign = matches!(bytes[end], b'+' | b'-')
                && end > 0
                && matches!(bytes[end - 1], b'e' | b'E');
            let exponent = matches!(bytes[end], b'e' | b'E')
                && bytes
                    .get(end + 1)
                    .is_some_and(|next| next.is_ascii_digit() || matches!(next, b'+' | b'-'));
            if bytes[end].is_ascii_digit() || bytes[end] == b'.' || exponent || exponent_sign {
                end += 1;
            } else {
                break;
            }
        }
        let (number, rest) = self.rest.split_at(end);
        self.rest = rest;
        number.parse().ok()
    }

    fn name(&mut self) -> Option<f64> {
        let end = self
            .rest
            .find(|character: char| {
                !(character.is_ascii_alphanumeric() || character == '_' || character == '#')
            })
            .unwrap_or(self.rest.len());
        let (name, rest) = self.rest.split_at(end);
        self.rest = rest;
        match name.trim_start_matches('#').to_ascii_lowercase().as_str() {
            "ppt_x" | "x" => Some(self.variables.x),
            "ppt_y" | "y" => Some(self.variables.y),
            "ppt_w" | "width" => Some(self.variables.width),
            "ppt_h" | "height" => Some(self.variables.height),
            "pi" => Some(std::f64::consts::PI),
            "e" => Some(std::f64::consts::E),
            function => {
                if !self.take('(') {
                    return None;
                }
                let first = self.sum()?;
                let second = if self.take(',') {
                    Some(self.sum()?)
                } else {
                    None
                };
                if !self.take(')') {
                    return None;
                }
                match (function, second) {
                    ("sin", None) => Some(first.sin()),
                    ("cos", None) => Some(first.cos()),
                    ("tan", None) => Some(first.tan()),
                    ("abs", None) => Some(first.abs()),
                    ("sqrt", None) => Some(first.sqrt()),
                    ("exp", None) => Some(first.exp()),
                    ("ln" | "log", None) => Some(first.ln()),
                    ("floor", None) => Some(first.floor()),
                    ("ceil", None) => Some(first.ceil()),
                    ("min", Some(second)) => Some(first.min(second)),
                    ("max", Some(second)) => Some(first.max(second)),
                    _ => None,
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SHAPE: Variables = Variables {
        x: 0.5,
        y: 0.25,
        width: 0.2,
        height: 0.1,
        value: 0.5,
    };

    #[test]
    fn the_formulas_both_programs_write() {
        for (formula, expected) in [
            ("#ppt_x", 0.5),
            ("1+#ppt_h/2", 1.05),
            ("1+height/2", 1.05),
            ("0-#ppt_w/2", -0.1),
            ("#ppt_w*0.70", 0.14),
            ("(-width/2)", -0.1),
            ("x-.2", 0.3),
            ("#ppt_y+0.1", 0.35),
            (
                "#ppt_w*sin(2.5*pi*$)",
                0.2 * (1.25 * std::f64::consts::PI).sin(),
            ),
            ("max(1, 2)", 2.0),
            ("1e-2", 0.01),
        ] {
            let value = evaluate(formula, &SHAPE);
            assert!(
                value.is_some_and(|value| (value - expected).abs() < 1e-9),
                "{formula} gave {value:?}"
            );
        }
    }

    #[test]
    fn what_cannot_be_read_is_nothing() {
        for formula in ["", "nonsense", "1+", "(1", "1/0", "sin(1,2)", "1 2"] {
            assert_eq!(evaluate(formula, &SHAPE), None, "{formula}");
        }
        assert_eq!(evaluate(&"(".repeat(100_000), &SHAPE), None);
    }
}
