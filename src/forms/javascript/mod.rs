//! Capability-limited JavaScript for AcroForm field events. This interpreter
//! receives only scalar field data. There is no PDF handle, global object,
//! host callback, dynamic source evaluation, async queue or persistent state.
#![forbid(unsafe_code)]
mod functions;
mod syntax;

use anyhow::{Context, Result, bail, ensure};
use std::{collections::HashMap, sync::Arc};
pub(super) use syntax::Program;
use syntax::{Expr, Statement};

pub(super) const MAX_VALUE: usize = 8192;

#[derive(Clone, Debug, PartialEq)]
enum Value {
    Text(String),
    Number(f64),
    Bool(bool),
    Field(String),
    Names(Arc<[String]>),
    Null,
    Undefined,
}
impl Value {
    fn number(&self) -> Result<f64> {
        Ok(match self {
            Self::Number(n) => *n,
            Self::Text(s) if s.trim().is_empty() => 0.,
            Self::Text(s) => s.trim().parse().unwrap_or(f64::NAN),
            Self::Bool(b) => u8::from(*b) as f64,
            Self::Null => 0.,
            Self::Undefined => f64::NAN,
            _ => bail!("Expected a scalar value"),
        })
    }
    fn finite(&self) -> Result<f64> {
        let n = self.number()?;
        ensure!(n.is_finite(), "Expected a finite number");
        Ok(n)
    }
    fn text(&self) -> Result<String> {
        Ok(match self {
            Self::Text(s) => s.clone(),
            Self::Number(n) if *n == 0. => "0".into(),
            Self::Number(n) => n.to_string(),
            Self::Bool(b) => b.to_string(),
            Self::Null => "null".into(),
            Self::Undefined => "undefined".into(),
            _ => bail!("Expected a scalar value"),
        })
    }
    fn truth(&self) -> bool {
        match self {
            Self::Text(s) => !s.is_empty(),
            Self::Number(n) => *n != 0. && !n.is_nan(),
            Self::Bool(b) => *b,
            Self::Null | Self::Undefined => false,
            _ => true,
        }
    }
}

// The longest decimal prefix accepted by parseFloat. All byte boundaries
// advanced here are ASCII, including the optional sign and exponent.
fn decimal_len(s: &str) -> usize {
    let bytes = s.as_bytes();
    let mut i = usize::from(matches!(bytes.first(), Some(b'+' | b'-')));
    let digits = i;
    while bytes.get(i).is_some_and(u8::is_ascii_digit) {
        i += 1;
    }
    if bytes.get(i) == Some(&b'.') {
        i += 1;
        while bytes.get(i).is_some_and(u8::is_ascii_digit) {
            i += 1;
        }
    }
    if i == digits || &s[digits..i] == "." {
        return 0;
    }
    if matches!(bytes.get(i), Some(b'e' | b'E')) {
        let mut j = i + 1;
        if matches!(bytes.get(j), Some(b'+' | b'-')) {
            j += 1;
        }
        if bytes.get(j).is_some_and(u8::is_ascii_digit) {
            while bytes.get(j).is_some_and(u8::is_ascii_digit) {
                j += 1;
            }
            i = j;
        }
    }
    i
}

fn binary(op: &str, a: Value, b: Value) -> Result<Value> {
    use Value::*;
    Ok(match op {
        "+" if matches!(a, Text(_)) || matches!(b, Text(_)) => Text(a.text()? + b.text()?.as_str()),
        "+" => Number(a.number()? + b.number()?),
        "-" => Number(a.number()? - b.number()?),
        "*" => Number(a.number()? * b.number()?),
        "/" => Number(a.number()? / b.number()?),
        "%" => Number(a.number()? % b.number()?),
        "==" | "!=" | "===" | "!==" => {
            let equal = if op.len() == 3 || std::mem::discriminant(&a) == std::mem::discriminant(&b)
            {
                a == b
            } else if matches!(a, Null | Undefined) || matches!(b, Null | Undefined) {
                matches!(a, Null | Undefined) && matches!(b, Null | Undefined)
            } else {
                a.number()? == b.number()?
            };
            Bool(equal != op.starts_with('!'))
        }
        "<" | ">" | "<=" | ">=" => {
            let ord = match (&a, &b) {
                (Text(a), Text(b)) => Some(a.encode_utf16().cmp(b.encode_utf16())),
                _ => a.number()?.partial_cmp(&b.number()?),
            };
            Bool(ord.is_some_and(|c| match op {
                "<" => c.is_lt(),
                ">" => c.is_gt(),
                "<=" => c.is_le(),
                _ => c.is_ge(),
            }))
        }
        _ => bail!("Unsupported operator"),
    })
}

/// One shared work budget per edit, including chained field calculations.
pub(super) struct Budget {
    steps: usize,
    bytes: usize,
}
impl Default for Budget {
    fn default() -> Self {
        Self {
            steps: 16384,
            bytes: 2 * 1024 * 1024,
        }
    }
}
impl Budget {
    fn charge(&mut self, bytes: usize) -> Result<()> {
        self.steps = self
            .steps
            .checked_sub(1)
            .context("Form operation limit exceeded")?;
        self.bytes = self
            .bytes
            .checked_sub(bytes)
            .context("Form value budget exceeded")?;
        Ok(())
    }
}

pub(super) type Fields<'a> = HashMap<&'a str, String>;

struct Event<'a> {
    name: &'a str,
    target: &'a str,
    source: Option<&'a str>,
    fields: &'a Fields<'a>,
    budget: &'a mut Budget,
    value: Value,
    accepted: bool,
    depth: usize,
    locals: HashMap<String, Value>,
}

impl Program {
    pub(super) fn run(
        &self,
        name: &str,
        target: &str,
        source: Option<&str>,
        value: &str,
        fields: &Fields<'_>,
        budget: &mut Budget,
    ) -> Result<String> {
        ensure!(value.len() <= MAX_VALUE, "Field too large for a script");
        let mut event = Event {
            name,
            target,
            source,
            fields,
            budget,
            value: Value::Text(value.into()),
            accepted: true,
            depth: 0,
            locals: HashMap::new(),
        };
        for statement in &self.0 {
            event.exec(statement)?;
        }
        ensure!(
            event.accepted,
            "This value was rejected by the PDF’s field rule"
        );
        ensure!(
            !matches!(event.value, Value::Undefined | Value::Null),
            "Missing script result"
        );
        if let Value::Number(n) = &event.value {
            ensure!(
                n.is_finite(),
                "The calculation did not produce a finite number"
            );
        }
        let result = event.value.text()?;
        ensure!(result.len() <= MAX_VALUE, "Script result too long");
        super::check_value(&result)?;
        Ok(result)
    }
}

impl Event<'_> {
    fn read(&self, key: &str) -> Result<Value> {
        Ok(match key {
            "event.value" => self.value.clone(),
            "event.rc" => Value::Bool(self.accepted),
            "event.willCommit" => Value::Bool(self.name == "Keystroke"),
            "event.name" => Value::Text(self.name.into()),
            "event.targetName" => Value::Text(self.target.into()),
            "event.target" => Value::Field(self.target.into()),
            "event.source" => self.source.map_or(Value::Null, |s| Value::Field(s.into())),
            _ => self
                .locals
                .get(key)
                .context("Uninitialized variable")?
                .clone(),
        })
    }

    fn exec(&mut self, s: &Statement) -> Result<()> {
        self.budget.charge(0)?;
        match s {
            Statement::Block(list) => {
                for statement in list {
                    self.exec(statement)?;
                }
            }
            Statement::If(test, yes, no) => {
                if self.eval(test)?.truth() {
                    self.exec(yes)?;
                } else if let Some(no) = no {
                    self.exec(no)?;
                }
            }
            Statement::Assign(key, op, expr) => {
                let mut value = self.eval(expr)?;
                if op != "=" {
                    value = binary(&op[..1], self.read(key)?, value)?;
                }
                self.measure(&value)?;
                match key.as_str() {
                    "event.value" => self.value = value,
                    "event.rc" => self.accepted = value.truth(),
                    _ => {
                        self.locals.insert(key.clone(), value);
                    }
                }
            }
            Statement::Run(e) => {
                self.eval(e)?;
            }
        }
        Ok(())
    }

    fn measure(&mut self, v: &Value) -> Result<()> {
        let size = match v {
            Value::Text(s) | Value::Field(s) => s.len(),
            _ => 0,
        };
        ensure!(size <= MAX_VALUE, "Form string too long");
        self.budget.charge(size)
    }

    fn eval(&mut self, e: &Expr) -> Result<Value> {
        // A parenthesized left operand can grow more levels when wrapped
        // in additional operators. Bound actual evaluation depth as well.
        ensure!(
            self.depth < syntax::MAX_DEPTH,
            "Expression too deep to evaluate"
        );
        self.depth += 1;
        let result = self.eval_inner(e);
        self.depth -= 1;
        result
    }

    fn eval_inner(&mut self, e: &Expr) -> Result<Value> {
        use Value::*;
        let value = match e {
            Expr::Literal(v) => v.clone(),
            Expr::Read(name) => self.read(name)?,
            Expr::Unary(op, e) => {
                let v = self.eval(e)?;
                match op.as_str() {
                    "!" => Bool(!v.truth()),
                    "-" => Number(-v.number()?),
                    _ => Number(v.number()?),
                }
            }
            Expr::Binary(op, l, r) => {
                let a = self.eval(l)?;
                match op.as_str() {
                    "&&" if !a.truth() => a,
                    "||" if a.truth() => a,
                    "&&" | "||" => self.eval(r)?,
                    _ => binary(op, a, self.eval(r)?)?,
                }
            }
            Expr::Choose(test, yes, no) => {
                if self.eval(test)?.truth() {
                    self.eval(yes)?
                } else {
                    self.eval(no)?
                }
            }
            Expr::Property(e, k) => match (self.eval(e)?, k.as_str()) {
                (Text(s), "length") => Number(s.encode_utf16().count() as f64),
                (Field(n), "name") => Text(n),
                (Field(n), key @ ("value" | "valueAsString")) => {
                    let s = self
                        .fields
                        .get(n.as_str())
                        .context("Unknown or protected field")?;
                    if key == "value"
                        && let Ok(n) = s.trim().parse::<f64>()
                        && n.is_finite()
                    {
                        Number(n)
                    } else {
                        Text(s.clone())
                    }
                }
                _ => bail!("Invalid field property"),
            },
            Expr::Matches(re, arg) => Bool(re.is_match(&self.eval(arg)?.text()?)),
            Expr::Call(name, args) => {
                let args = args
                    .iter()
                    .map(|a| self.eval(a))
                    .collect::<Result<Vec<_>>>()?;
                self.call(name, &args)?
            }
            Expr::Method(base, key, args) => {
                let v = self.eval(base)?;
                let args = args
                    .iter()
                    .map(|a| self.eval(a))
                    .collect::<Result<Vec<_>>>()?;
                functions::method(v, key, &args)?
            }
        };
        self.measure(&value)?;
        Ok(value)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    fn run(code: &str, event: &str, value: &str) -> Result<String> {
        Program::parse(code)?.run(
            event,
            "Result",
            None,
            value,
            &Fields::new(),
            &mut Budget::default(),
        )
    }

    #[test]
    fn customary_formats_keep_canonical_numbers_and_javascript_rounding() {
        let price = "AFNumber_Keystroke(2, 2, 0, 0, '', false);";
        for value in ["1.234,50", "1234.5", "+1234,50"] {
            assert_eq!(run(price, "Keystroke", value).unwrap(), "1234.5");
        }
        for value in ["++1", "1.2.34,50", "--2", "1,50,10", "2.000,1x"] {
            assert!(run(price, "Keystroke", value).is_err());
        }
        assert_eq!(
            run("AFNumber_Format(2,2,2,0,' €',false);", "Format", "-1234.5").unwrap(),
            "(1.234,50 €)"
        );
        assert_eq!(
            run("AFPercent_Keystroke(1,3);", "Keystroke", "12,5%").unwrap(),
            "0.125"
        );
        assert_eq!(
            run("AFPercent_Format(1,3);", "Format", "0.125").unwrap(),
            "12,5%"
        );
        assert_eq!(
            run(
                "event.value = util.printf('USD %.2f', -1.125);",
                "Format",
                ""
            )
            .unwrap(),
            "USD -1.13"
        );
        assert_eq!(run("event.value = (2.5).toFixed(0) + ' ' + (0.125).toFixed(2) + ' ' + (1.005).toFixed(2);","Format","").unwrap(),"3 0.13 1.00");
        assert_eq!(
            run("event.value=Math.round(-1.5);", "Calculate", "").unwrap(),
            "-1"
        );
        assert_eq!(
            run("AFDate_FormatEx('mm/dd/yyyy');", "Format", "2/29/2024").unwrap(),
            "02/29/2024"
        );
        assert!(
            run(
                "AFDate_KeystrokeEx('mm/dd/yyyy');",
                "Keystroke",
                "2/29/2025"
            )
            .is_err()
        );
    }

    #[test]
    fn localized_amounts_and_digit_masks_respect_their_event() {
        let calc = |code| run(code, "Calculate", "");
        assert_eq!(
            calc("event.value = AFMakeNumber(' 302,80 ') + AFMakeNumber(7);").unwrap(),
            "309.8"
        );
        assert_eq!(
            calc("event.value = AFMakeNumber('') === null;").unwrap(),
            "true"
        );
        assert_eq!(
            calc("event.value = AFMakeNumber('1e999') === null;").unwrap(),
            "true"
        );
        assert_eq!(
            calc("event.value = isNaN(Number('13,45'));").unwrap(),
            "true"
        );
        for (kind, raw, display) in [
            (0, "01234", "01234"),
            (1, "012345678", "01234-5678"),
            (2, "5550123", "555-0123"),
            (2, "2025550123", "(202) 555-0123"),
            (3, "000000000", "000-00-0000"),
        ] {
            let validate = format!("AFSpecial_Keystroke({kind});");
            let format = format!("AFSpecial_Format({kind});");
            for value in [raw, display, ""] {
                assert_eq!(run(&validate, "Keystroke", value).unwrap(), value);
            }
            assert_eq!(run(&format, "Format", raw).unwrap(), display);
            assert!(run(&validate, "Keystroke", &format!("X{raw}")).is_err());
            assert!(run(&validate, "Format", raw).is_err());
            assert!(run(&format, "Calculate", raw).is_err());
        }
        assert!(run("AFSpecial_Keystroke(0);", "Keystroke", "0012").is_err());
        assert!(run("AFSpecial_Keystroke(4);", "Keystroke", "00123").is_err());
    }

    #[test]
    fn budgets_bound_deep_expressions_string_growth_and_successive_events() {
        let deep = (0..8).fold("1".to_owned(), |s, _| format!("({s} + 1 + 1 + 1 + 1)"));
        assert!(run(&format!("event.value={deep};"), "Calculate", "").is_err());
        assert!(run(&"event.value += event.value;".repeat(16), "Format", "ab").is_err());
        let program = Program::parse("event.value += 'x';").unwrap();
        for mut budget in [
            Budget {
                steps: 4,
                bytes: 100,
            },
            Budget {
                steps: 64,
                bytes: 5,
            },
        ] {
            let fields = Fields::new();
            let mut next = || program.run("Format", "Result", None, "a", &fields, &mut budget);
            assert_eq!(next().unwrap(), "ax");
            assert!(next().is_err());
        }
    }

    proptest! {
        #[test]
        fn field_math_keeps_inputs_unchanged(a in -50000i32..50000, b in -50000i32..50000) {
            let fields=Fields::from([("a",a.to_string()),("b",b.to_string())]);
            for (op,expected) in [("SUM",(a+b) as f64),("AVG",(a+b) as f64 / 2.),("PRD",a as f64*b as f64),("MAX",a.max(b) as f64),("MIN",a.min(b) as f64)] {
                let program=Program::parse(&format!("AFSimple_Calculate('{op}', ['a','b']);")).unwrap();
                let result=program.run("Calculate","Result",None,"",&fields,&mut Budget::default()).unwrap();
                prop_assert_eq!(result.parse::<f64>().unwrap(),expected);
            }
            prop_assert_eq!(&fields["a"], &a.to_string());
            prop_assert_eq!(&fields["b"], &b.to_string());
        }
        #[test]
        fn arbitrary_script_and_input_do_not_panic(code in ".{0,220}", input in ".{0,120}") {
            for source in [code.clone(),format!("event.value = {code};"),format!("event.rc = /{code}/.test(event.value);")] {
                if let Ok(result)=run(&source,"Validate",&input) {
                    prop_assert!(result.len()<=MAX_VALUE);
                }
            }
        }
    }
}
