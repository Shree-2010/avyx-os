//! The "Ask" part of Search or Ask: small answers that need no network and no model.
//!
//! * a sum typed into the search field is worked out (`12*(3+4)`, `sqrt(2)`, `2^10`);
//! * a text that starts with `>` is a command to run;
//! * a text that matches no application can be searched for on the web.
//!
//! This is a calculator, a command line and a web-search shortcut. It is not a voice assistant and not an AI.

#[derive(Clone, Debug, PartialEq)]
pub enum Ask {
    None,
    /// The result of a sum, as text.
    Calc(String),
    /// A command line to run.
    Run(String),
    /// A web search for this text.
    Web(String),
}

/// What the text typed into the launcher asks for, when no application is meant. `app_matches` tells whether any
/// application matches the text.
pub fn classify(text: &str, app_matches: bool) -> Ask {
    let t = text.trim();
    if t.is_empty() {
        return Ask::None;
    }
    if let Some(cmd) = t.strip_prefix('>') {
        let c = cmd.trim();
        return if c.is_empty() { Ask::None } else { Ask::Run(c.to_string()) };
    }
    if let Some(r) = calc(t) {
        return Ask::Calc(r);
    }
    if !app_matches {
        return Ask::Web(t.to_string());
    }
    Ask::None
}

/// The address of a web search for `text` (DuckDuckGo, which does not need an account).
pub fn web_url(text: &str) -> String {
    format!("https://duckduckgo.com/?q={}", avyx_ui::gtk::glib::Uri::escape_string(text, None::<&str>, false))
}

/// Works out a sum. Returns None when the text is not a sum or is just a number.
pub fn calc(text: &str) -> Option<String> {
    let mut p = Parser { s: text.chars().collect(), i: 0, ops: 0 };
    let v = p.expr()?;
    p.ws();
    if p.i != p.s.len() || p.ops == 0 || !v.is_finite() {
        return None;
    }
    Some(format_number(v))
}

fn format_number(v: f64) -> String {
    if v == v.trunc() && v.abs() < 1e15 {
        return format!("{}", v as i64);
    }
    let s = format!("{:.10}", v);
    let s = s.trim_end_matches('0').trim_end_matches('.');
    if s.len() > 18 {
        return format!("{:e}", v);
    }
    s.to_string()
}

struct Parser {
    s: Vec<char>,
    i: usize,
    /// operators and functions seen, so that a bare number is not offered as a calculation
    ops: usize,
}

impl Parser {
    fn ws(&mut self) {
        while self.i < self.s.len() && self.s[self.i].is_whitespace() {
            self.i += 1;
        }
    }

    fn peek(&mut self) -> Option<char> {
        self.ws();
        self.s.get(self.i).copied()
    }

    fn expr(&mut self) -> Option<f64> {
        let mut v = self.term()?;
        while let Some(c) = self.peek() {
            match c {
                '+' => {
                    self.i += 1;
                    self.ops += 1;
                    v += self.term()?;
                }
                '-' | '−' => {
                    self.i += 1;
                    self.ops += 1;
                    v -= self.term()?;
                }
                _ => break,
            }
        }
        Some(v)
    }

    fn term(&mut self) -> Option<f64> {
        let mut v = self.power()?;
        while let Some(c) = self.peek() {
            match c {
                '*' | '×' | 'x' | 'X' => {
                    self.i += 1;
                    self.ops += 1;
                    v *= self.power()?;
                }
                '/' | '÷' => {
                    self.i += 1;
                    self.ops += 1;
                    let d = self.power()?;
                    if d == 0.0 {
                        return None;
                    }
                    v /= d;
                }
                '%' => {
                    self.i += 1;
                    self.ops += 1;
                    let d = self.power()?;
                    if d == 0.0 {
                        return None;
                    }
                    v %= d;
                }
                _ => break,
            }
        }
        Some(v)
    }

    fn power(&mut self) -> Option<f64> {
        let base = self.unary()?;
        if self.peek() == Some('^') {
            self.i += 1;
            self.ops += 1;
            let e = self.power()?; // right to left
            return Some(base.powf(e));
        }
        Some(base)
    }

    fn unary(&mut self) -> Option<f64> {
        match self.peek()? {
            '-' | '−' => {
                self.i += 1;
                Some(-self.unary()?)
            }
            '+' => {
                self.i += 1;
                self.unary()
            }
            _ => self.atom(),
        }
    }

    fn atom(&mut self) -> Option<f64> {
        let c = self.peek()?;
        if c == '(' {
            self.i += 1;
            let v = self.expr()?;
            if self.peek()? != ')' {
                return None;
            }
            self.i += 1;
            return Some(v);
        }
        if c.is_ascii_digit() || c == '.' {
            let start = self.i;
            while self.i < self.s.len() && (self.s[self.i].is_ascii_digit() || self.s[self.i] == '.') {
                self.i += 1;
            }
            let t: String = self.s[start..self.i].iter().collect();
            return t.parse().ok();
        }
        if c.is_ascii_alphabetic() {
            let start = self.i;
            while self.i < self.s.len() && self.s[self.i].is_ascii_alphabetic() {
                self.i += 1;
            }
            let name: String = self.s[start..self.i].iter().collect::<String>().to_lowercase();
            match name.as_str() {
                "pi" => return Some(std::f64::consts::PI),
                "e" => return Some(std::f64::consts::E),
                _ => {}
            }
            if self.peek()? != '(' {
                return None;
            }
            self.i += 1;
            let a = self.expr()?;
            if self.peek()? != ')' {
                return None;
            }
            self.i += 1;
            self.ops += 1;
            return match name.as_str() {
                "sqrt" if a >= 0.0 => Some(a.sqrt()),
                "abs" => Some(a.abs()),
                "sin" => Some(a.sin()),
                "cos" => Some(a.cos()),
                "tan" => Some(a.tan()),
                "ln" if a > 0.0 => Some(a.ln()),
                "log" if a > 0.0 => Some(a.log10()),
                "round" => Some(a.round()),
                "floor" => Some(a.floor()),
                "ceil" => Some(a.ceil()),
                _ => None,
            };
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sums() {
        assert_eq!(calc("2+2").as_deref(), Some("4"));
        assert_eq!(calc("12*(3+4)").as_deref(), Some("84"));
        assert_eq!(calc("2^10").as_deref(), Some("1024"));
        assert_eq!(calc("1/4").as_deref(), Some("0.25"));
        assert_eq!(calc("sqrt(16)").as_deref(), Some("4"));
        assert_eq!(calc("-3 * 2").as_deref(), Some("-6"));
        assert_eq!(calc("10 % 4").as_deref(), Some("2"));
    }

    #[test]
    fn not_sums() {
        assert_eq!(calc("42"), None);
        assert_eq!(calc("firefox"), None);
        assert_eq!(calc("1/0"), None);
        assert_eq!(calc("2+"), None);
        assert_eq!(calc("(1+2"), None);
        assert_eq!(calc("settings"), None);
    }

    #[test]
    fn classes() {
        assert_eq!(classify("> ls -l", false), Ask::Run("ls -l".into()));
        assert_eq!(classify("3*3", true), Ask::Calc("9".into()));
        assert_eq!(classify("weather today", false), Ask::Web("weather today".into()));
        assert_eq!(classify("files", true), Ask::None);
    }
}
