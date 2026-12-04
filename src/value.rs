use std::cell::RefCell;
use std::fmt;
use std::rc::Rc;

#[derive(Debug, Clone)]
pub struct ObjectInstance {
    pub class_id: u16,
    pub fields: Vec<Value>,
}

#[derive(Debug, Clone)]
pub enum Value {
    Int(i64),
    Float(f64),
    Bool(bool),
    Nil,
    Str(Rc<String>),
    Array(Rc<RefCell<Vec<Value>>>),
    Hash(Rc<RefCell<Vec<(Value, Value)>>>),
    Object(Rc<RefCell<ObjectInstance>>),
}

impl Value {
    #[inline(always)]
    pub fn is_truthy(&self) -> bool {
        !matches!(self, Value::Bool(false) | Value::Nil)
    }

    #[inline(always)]
    pub fn as_f64(&self) -> Option<f64> {
        match self {
            Value::Float(f) => Some(*f),
            Value::Int(i) => Some(*i as f64),
            _ => None,
        }
    }

    pub fn to_ruby_string(&self, class_names: &[String]) -> String {
        match self {
            Value::Int(i) => i.to_string(),
            Value::Float(f) => rb_format_float(*f),
            Value::Bool(b) => b.to_string(),
            Value::Nil => String::new(),
            Value::Str(s) => (**s).clone(),
            Value::Array(arr) => {
                let borrowed = arr.borrow();
                let parts: Vec<String> = borrowed
                    .iter()
                    .map(|v| v.to_inspect_string(class_names))
                    .collect();
                format!("[{}]", parts.join(", "))
            }
            Value::Hash(entries) => {
                let borrowed = entries.borrow();
                let parts: Vec<String> = borrowed
                    .iter()
                    .map(|(k, v)| {
                        format!(
                            "{}=>{}",
                            k.to_inspect_string(class_names),
                            v.to_inspect_string(class_names)
                        )
                    })
                    .collect();
                format!("{{{}}}", parts.join(", "))
            }
            Value::Object(obj) => {
                let borrowed = obj.borrow();
                let cname = class_names
                    .get(borrowed.class_id as usize)
                    .map(|s| s.as_str())
                    .unwrap_or("Object");
                format!("#<{}>", cname)
            }
        }
    }

    pub fn to_inspect_string(&self, class_names: &[String]) -> String {
        match self {
            Value::Nil => "nil".to_string(),
            Value::Str(s) => format!("\"{}\"", s.replace('\\', "\\\\").replace('"', "\\\"")),
            other => other.to_ruby_string(class_names),
        }
    }

    pub fn equals(&self, other: &Value) -> bool {
        match (self, other) {
            (Value::Int(a), Value::Int(b)) => a == b,
            (Value::Float(a), Value::Float(b)) => a == b,
            (Value::Int(a), Value::Float(b)) => (*a as f64) == *b,
            (Value::Float(a), Value::Int(b)) => *a == (*b as f64),
            (Value::Bool(a), Value::Bool(b)) => a == b,
            (Value::Nil, Value::Nil) => true,
            (Value::Str(a), Value::Str(b)) => a == b,
            (Value::Array(a), Value::Array(b)) => {
                let ba = a.borrow();
                let bb = b.borrow();
                ba.len() == bb.len() && ba.iter().zip(bb.iter()).all(|(x, y)| x.equals(y))
            }
            (Value::Hash(a), Value::Hash(b)) => {
                let ba = a.borrow();
                let bb = b.borrow();
                ba.len() == bb.len()
                    && ba.iter().all(|(ka, va)| {
                        bb.iter()
                            .find(|(kb, _)| ka.equals(kb))
                            .map(|(_, vb)| va.equals(vb))
                            .unwrap_or(false)
                    })
            }
            (Value::Object(a), Value::Object(b)) => Rc::ptr_eq(a, b),
            _ => false,
        }
    }
}

impl fmt::Display for Value {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.to_ruby_string(&[]))
    }
}

#[inline(always)]
pub fn rb_idiv(a: i64, b: i64) -> i64 {
    let d = a / b;
    let r = a % b;
    if r != 0 && ((r < 0) != (b < 0)) {
        d - 1
    } else {
        d
    }
}

#[inline(always)]
pub fn rb_imod(a: i64, b: i64) -> i64 {
    let r = a % b;
    if r != 0 && ((r < 0) != (b < 0)) {
        r + b
    } else {
        r
    }
}

#[inline(always)]
pub fn rb_format_float(v: f64) -> String {
    if v.is_nan() {
        return "NaN".to_string();
    }
    if v.is_infinite() {
        return if v.is_sign_positive() {
            "Infinity".to_string()
        } else {
            "-Infinity".to_string()
        };
    }
    let s = format!("{}", v);
    if !s.contains('.') && !s.contains('e') && !s.contains('E') {
        format!("{}.0", s)
    } else {
        s
    }
}

/// Formats Ruby `sprintf(fmt, ...)` or `fmt % val` expressions.
pub fn rb_sprintf(fmt_str: &str, args: &[Value], class_names: &[String]) -> String {
    let chars: Vec<char> = fmt_str.chars().collect();
    let mut out = String::with_capacity(fmt_str.len() + 16);
    let mut i = 0usize;
    let mut arg_idx = 0usize;

    while i < chars.len() {
        if chars[i] != '%' {
            out.push(chars[i]);
            i += 1;
            continue;
        }
        i += 1;
        if i < chars.len() && chars[i] == '%' {
            out.push('%');
            i += 1;
            continue;
        }

        // Parse optional flags (`-`, `+`, `0`, ` `)
        let mut left_align = false;
        let mut zero_pad = false;
        let mut plus_sign = false;
        while i < chars.len() {
            match chars[i] {
                '-' => {
                    left_align = true;
                    i += 1;
                }
                '0' => {
                    zero_pad = true;
                    i += 1;
                }
                '+' => {
                    plus_sign = true;
                    i += 1;
                }
                ' ' => {
                    i += 1;
                }
                _ => break,
            }
        }

        // Parse optional width
        let mut width: usize = 0;
        while i < chars.len() && chars[i].is_ascii_digit() {
            width = width * 10 + (chars[i] as usize - '0' as usize);
            i += 1;
        }

        // Parse optional `.precision`
        let mut precision: Option<usize> = None;
        if i < chars.len() && chars[i] == '.' {
            i += 1;
            let mut p = 0usize;
            while i < chars.len() && chars[i].is_ascii_digit() {
                p = p * 10 + (chars[i] as usize - '0' as usize);
                i += 1;
            }
            precision = Some(p);
        }

        if i >= chars.len() {
            break;
        }
        let spec = chars[i];
        i += 1;

        let arg = args.get(arg_idx).cloned().unwrap_or(Value::Nil);
        arg_idx += 1;

        let formatted = match spec {
            'd' | 'i' => {
                let iv = match &arg {
                    Value::Int(v) => *v,
                    Value::Float(f) => *f as i64,
                    _ => 0,
                };
                if plus_sign && iv >= 0 {
                    format!("+{}", iv)
                } else {
                    format!("{}", iv)
                }
            }
            'x' => {
                let iv = match &arg {
                    Value::Int(v) => *v,
                    _ => 0,
                };
                format!("{:x}", iv)
            }
            'f' => {
                let fv = arg.as_f64().unwrap_or(0.0);
                let prec = precision.unwrap_or(6);
                if plus_sign && fv >= 0.0 {
                    format!("+{:.*}", prec, fv)
                } else {
                    format!("{:.*}", prec, fv)
                }
            }
            'e' => {
                let fv = arg.as_f64().unwrap_or(0.0);
                let prec = precision.unwrap_or(6);
                format!("{:.*e}", prec, fv)
            }
            's' => arg.to_ruby_string(class_names),
            _ => arg.to_ruby_string(class_names),
        };

        if width > formatted.len() {
            let pad = width - formatted.len();
            if left_align {
                out.push_str(&formatted);
                for _ in 0..pad {
                    out.push(' ');
                }
            } else if zero_pad && !left_align {
                if formatted.starts_with('-') || formatted.starts_with('+') {
                    let sign = &formatted[0..1];
                    let rest = &formatted[1..];
                    out.push_str(sign);
                    for _ in 0..pad {
                        out.push('0');
                    }
                    out.push_str(rest);
                } else {
                    for _ in 0..pad {
                        out.push('0');
                    }
                    out.push_str(&formatted);
                }
            } else {
                for _ in 0..pad {
                    out.push(' ');
                }
                out.push_str(&formatted);
            }
        } else {
            out.push_str(&formatted);
        }
    }

    out
}
