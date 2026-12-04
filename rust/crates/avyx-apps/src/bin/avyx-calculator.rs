//! AVYX Calculator: + - × ÷ %, parentheses, decimals, keyboard input. The expression is parsed by a small
//! recursive-descent parser; nothing is ever passed to a shell or an interpreter.
use avyx_apps::run;
use avyx_core::config::px;
use gtk::glib;
use gtk::prelude::*;
use std::cell::RefCell;
use std::rc::Rc;

#[derive(Clone, Copy, Debug, PartialEq)]
enum Tok {
    Num(f64),
    Op(char),
    Open,
    Close,
}

fn tokenize(s: &str) -> Result<Vec<Tok>, String> {
    let mut out = Vec::new();
    let cs: Vec<char> = s.chars().collect();
    let mut i = 0;
    while i < cs.len() {
        let c = cs[i];
        match c {
            ' ' => i += 1,
            '0'..='9' | '.' => {
                let st = i;
                while i < cs.len() && (cs[i].is_ascii_digit() || cs[i] == '.') {
                    i += 1;
                }
                let t: String = cs[st..i].iter().collect();
                out.push(Tok::Num(t.parse::<f64>().map_err(|_| "Invalid number".to_string())?));
            }
            '+' => {
                out.push(Tok::Op('+'));
                i += 1;
            }
            '-' | '−' => {
                out.push(Tok::Op('-'));
                i += 1;
            }
            '*' | '×' => {
                out.push(Tok::Op('*'));
                i += 1;
            }
            '/' | '÷' => {
                out.push(Tok::Op('/'));
                i += 1;
            }
            '%' => {
                out.push(Tok::Op('%'));
                i += 1;
            }
            '(' => {
                out.push(Tok::Open);
                i += 1;
            }
            ')' => {
                out.push(Tok::Close);
                i += 1;
            }
            _ => return Err("Unexpected character".into()),
        }
    }
    Ok(out)
}

struct Parser {
    t: Vec<Tok>,
    i: usize,
}

impl Parser {
    fn peek(&self) -> Option<Tok> {
        self.t.get(self.i).copied()
    }
    fn expr(&mut self) -> Result<f64, String> {
        let mut v = self.term()?;
        while let Some(Tok::Op(c)) = self.peek() {
            if c != '+' && c != '-' {
                break;
            }
            self.i += 1;
            let r = self.term()?;
            if c == '+' { v += r } else { v -= r }
        }
        Ok(v)
    }
    fn term(&mut self) -> Result<f64, String> {
        let mut v = self.unary()?;
        while let Some(Tok::Op(c)) = self.peek() {
            if c != '*' && c != '/' {
                break;
            }
            self.i += 1;
            let r = self.unary()?;
            if c == '*' {
                v *= r
            } else {
                if r == 0.0 {
                    return Err("Cannot divide by zero".into());
                }
                v /= r
            }
        }
        Ok(v)
    }
    fn unary(&mut self) -> Result<f64, String> {
        match self.peek() {
            Some(Tok::Op('-')) => {
                self.i += 1;
                Ok(-self.unary()?)
            }
            Some(Tok::Op('+')) => {
                self.i += 1;
                self.unary()
            }
            _ => self.postfix(),
        }
    }
    fn postfix(&mut self) -> Result<f64, String> {
        let mut v = self.primary()?;
        while self.peek() == Some(Tok::Op('%')) {
            self.i += 1;
            v /= 100.0;
        }
        Ok(v)
    }
    fn primary(&mut self) -> Result<f64, String> {
        match self.peek() {
            Some(Tok::Num(n)) => {
                self.i += 1;
                Ok(n)
            }
            Some(Tok::Open) => {
                self.i += 1;
                let v = self.expr()?;
                if self.peek() != Some(Tok::Close) {
                    return Err("Missing )".into());
                }
                self.i += 1;
                Ok(v)
            }
            _ => Err("Incomplete expression".into()),
        }
    }
}

fn eval(s: &str) -> Result<f64, String> {
    let mut p = Parser { t: tokenize(s)?, i: 0 };
    let v = p.expr()?;
    if p.i != p.t.len() {
        return Err("Unexpected symbol".into());
    }
    if v.is_finite() { Ok(v) } else { Err("Result is too large".into()) }
}

fn fmt(v: f64) -> String {
    if v == v.trunc() && v.abs() < 1e15 {
        return format!("{}", v as i64);
    }
    let s = format!("{:.10}", v);
    let s = s.trim_end_matches('0').trim_end_matches('.');
    s.to_string()
}

struct Calc {
    expr: RefCell<String>,
    shown: gtk::Label,
    result: gtk::Label,
    done: RefCell<bool>,
}

impl Calc {
    fn refresh(&self) {
        let e = self.expr.borrow();
        self.shown.set_text(if e.is_empty() { "0" } else { e.as_str() });
        match eval(&e) {
            Ok(v) if !e.is_empty() && e.chars().any(|c| "+-−×÷%*/".contains(c)) => self.result.set_text(&format!("= {}", fmt(v))),
            _ => self.result.set_text(""),
        }
    }
    fn press(&self, k: &str) {
        let mut e = self.expr.borrow_mut();
        let was_done = *self.done.borrow();
        match k {
            "C" => e.clear(),
            "⌫" => {
                e.pop();
            }
            "=" => {
                match eval(&e) {
                    Ok(v) => {
                        *e = fmt(v);
                        *self.done.borrow_mut() = true;
                    }
                    Err(m) => {
                        drop(e);
                        self.result.set_text(&m);
                        return;
                    }
                }
            }
            "±" => {
                if e.starts_with('−') {
                    e.remove(0);
                } else if !e.is_empty() {
                    e.insert(0, '−');
                }
            }
            d => {
                let is_op = d.chars().all(|c| "+−×÷%".contains(c));
                if was_done && !is_op {
                    e.clear();
                }
                *self.done.borrow_mut() = false;
                // replace a trailing operator instead of stacking two
                if is_op && d != "%" {
                    if let Some(last) = e.chars().last() {
                        if "+−×÷".contains(last) {
                            e.pop();
                        }
                    }
                }
                e.push_str(d);
            }
        }
        if k != "=" {
            *self.done.borrow_mut() = false;
        }
        drop(e);
        self.refresh();
    }
}

fn main() -> glib::ExitCode {
    run("org.avyx.calculator", "Calculator", 340, 520, |win| {
        let c = Rc::new(Calc { expr: RefCell::new(String::new()), shown: gtk::Label::new(Some("0")), result: gtk::Label::new(None), done: RefCell::new(false) });
        c.shown.set_xalign(1.0);
        c.shown.set_markup("0");
        c.shown.add_css_class("calc-expr");
        c.result.set_xalign(1.0);
        c.result.add_css_class("dim-label");
        let root = gtk::Box::new(gtk::Orientation::Vertical, px(10));
        root.set_margin_top(px(12));
        root.set_margin_bottom(px(14));
        root.set_margin_start(px(14));
        root.set_margin_end(px(14));
        let disp = gtk::Box::new(gtk::Orientation::Vertical, px(2));
        disp.set_margin_bottom(px(6));
        disp.append(&c.result);
        disp.append(&c.shown);
        root.append(&disp);
        let grid = gtk::Grid::new();
        grid.set_row_spacing(px(8) as u32);
        grid.set_column_spacing(px(8) as u32);
        grid.set_row_homogeneous(true);
        grid.set_column_homogeneous(true);
        grid.set_vexpand(true);
        let keys = [["C", "⌫", "%", "÷"], ["7", "8", "9", "×"], ["4", "5", "6", "−"], ["1", "2", "3", "+"], ["±", "0", ".", "="]];
        for (r, row) in keys.iter().enumerate() {
            for (ci, k) in row.iter().enumerate() {
                let b = gtk::Button::with_label(k);
                b.add_css_class("btn");
                b.add_css_class("calc-key");
                if *k == "=" {
                    b.add_css_class("primary");
                } else if "÷×−+".contains(*k) {
                    b.add_css_class("calc-op");
                }
                let cc = c.clone();
                let key = k.to_string();
                b.connect_clicked(move |_| cc.press(&key));
                grid.attach(&b, ci as i32, r as i32, 1, 1);
            }
        }
        root.append(&grid);

        let kc = gtk::EventControllerKey::new();
        let cc = c.clone();
        kc.connect_key_pressed(move |_, key, _, _| {
            use gtk::gdk::Key;
            match key {
                Key::Return | Key::KP_Enter => cc.press("="),
                Key::BackSpace => cc.press("⌫"),
                Key::Escape | Key::Delete => cc.press("C"),
                k => match k.to_unicode() {
                    Some(ch) if ch.is_ascii_digit() || ch == '.' => cc.press(&ch.to_string()),
                    Some('=') => cc.press("="),
                    Some('+') => cc.press("+"),
                    Some('-') => cc.press("−"),
                    Some('*') => cc.press("×"),
                    Some('/') => cc.press("÷"),
                    Some('%') => cc.press("%"),
                    Some('(') => cc.press("("),
                    Some(')') => cc.press(")"),
                    _ => return glib::Propagation::Proceed,
                },
            }
            glib::Propagation::Stop
        });
        win.add_controller(kc);
        root.upcast()
    })
}
