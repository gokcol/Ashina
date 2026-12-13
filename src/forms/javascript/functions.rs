//! Explicit Acrobat field helpers and scalar JavaScript built-ins.
use super::{Event, Value, decimal_len};
use Value::{Bool, Number, Text, Undefined};
use anyhow::{Context, Result, bail, ensure};

pub(super) fn allowed(name: &str) -> bool {
    matches!(
        name,
        "Number"
            | "String"
            | "isNaN"
            | "isFinite"
            | "parseFloat"
            | "parseInt"
            | "Math.abs"
            | "Math.round"
            | "Math.ceil"
            | "Math.floor"
            | "Math.min"
            | "Math.max"
            | "Math.pow"
            | "Math.sqrt"
            | "getField"
            | "this.getField"
            | "AFMakeNumber"
            | "AFSpecial_Keystroke"
            | "AFSpecial_Format"
            | "AFSimple_Calculate"
            | "AFRange_Validate"
            | "AFNumber_Format"
            | "AFNumber_Keystroke"
            | "AFPercent_Format"
            | "AFPercent_Keystroke"
            | "AFDate_FormatEx"
            | "AFDate_KeystrokeEx"
            | "util.printf"
            | "app.alert"
    )
}

fn index(value: &Value, max: usize) -> Result<usize> {
    let n = value.finite()?;
    ensure!(
        n >= 0. && n <= max as f64 && n.fract() == 0.,
        "Invalid format parameter"
    );
    Ok(n as usize)
}

pub(super) fn method(v: Value, name: &str, args: &[Value]) -> Result<Value> {
    Ok(Text(match (name, args) {
        ("toFixed", []) => decimal(v.finite()?, 0),
        ("toFixed", [n]) => decimal(v.finite()?, index(n, 12)?),
        ("toString", []) => v.text()?,
        ("trim", []) => v.text()?.trim().into(),
        ("toUpperCase", []) => v.text()?.to_uppercase(),
        ("toLowerCase", []) => v.text()?.to_lowercase(),
        _ => bail!("Invalid method arguments"),
    }))
}

// JavaScript rounds exact halfway cases away from zero. Rust's display
// formatter rounds ties to even. Detect a true tie by scaling the binary
// fraction by 2^digits (the remaining factor 5^digits is odd).
fn decimal(n: f64, digits: usize) -> String {
    let binary = n.abs() * (1_u64 << digits) as f64;
    if binary.fract() != 0.5 {
        return format!("{:.*}", digits, if n == 0. { 0. } else { n });
    }
    // A binary64 with a half bit has at most 53 significant bits. Even
    // after multiplying by 5^12 the scaled integer fits comfortably.
    let twice = (binary * 2.) as u128 * 5_u128.pow(digits as u32);
    let mut out = format!("{:0width$}", twice.div_ceil(2), width = digits + 1);
    if digits > 0 {
        out.insert(out.len() - digits, '.');
    }
    if n < 0. {
        out.insert(0, '-');
    }
    out
}

fn fixed(n: f64, decimals: usize, style: usize) -> Result<String> {
    ensure!(n.is_finite(), "Invalid number");
    let raw = decimal(n.abs(), decimals);
    let (whole, fraction) = raw.split_once('.').unwrap_or((&raw, ""));
    let mut out = String::new();
    let group = match style {
        0 => Some(','),
        2 => Some('.'),
        4 => Some(' '),
        _ => None,
    };
    for (i, digit) in whole.chars().enumerate() {
        if let Some(group) = group
            && i > 0
            && (whole.len() - i).is_multiple_of(3)
        {
            out.push(group);
        }
        out.push(digit);
    }
    if decimals > 0 {
        out.push(if matches!(style, 2 | 3) { ',' } else { '.' });
        out.push_str(fraction);
    }
    Ok(out)
}

// The pre-defined Acrobat masks accept digits or the displayed spelling.
// Keep the original input in /V (including leading zeros) and format only /AP.
fn special(raw: &str, kind: usize) -> Result<String> {
    if raw.is_empty() {
        return Ok(String::new());
    }
    let digits: String = raw.chars().filter(char::is_ascii_digit).collect();
    let formatted = match (kind, digits.len()) {
        (0, 5) => digits.clone(),
        (1, 9) => format!("{}-{}", &digits[..5], &digits[5..]),
        (2, 7) => format!("{}-{}", &digits[..3], &digits[3..]),
        (2, 10) => format!("({}) {}-{}", &digits[..3], &digits[3..6], &digits[6..]),
        (3, 9) => format!("{}-{}-{}", &digits[..3], &digits[3..5], &digits[5..]),
        _ => bail!("Entry does not match the field's digit mask"),
    };
    ensure!(
        raw == digits || raw == formatted,
        "Unexpected characters in field"
    );
    Ok(formatted)
}

fn printf(pattern: &str, v: &Value) -> Result<String> {
    let (prefix, spec) = pattern
        .split_once('%')
        .context("Expected a numeric format")?;
    let (digits, suffix) = spec
        .strip_prefix('.')
        .unwrap_or(spec)
        .split_once('f')
        .context("Expected %f or %.nf")?;
    ensure!(
        !suffix.contains('%') && (digits.is_empty() || spec.starts_with('.')),
        "Unsupported numeric format"
    );
    let n = if digits.is_empty() {
        6
    } else {
        digits.parse::<usize>()?
    };
    ensure!(n <= 12, "Too many decimal digits");
    Ok(format!("{prefix}{}{suffix}", decimal(v.finite()?, n)))
}

// Normalize a localized number once at commit. PDF values and formulas always
// use the canonical decimal point. Group separators must be in groups of three.
fn input_number(value: &str, style: usize, percent: bool) -> Result<String> {
    let raw = value.trim();
    if raw.is_empty() {
        return Ok(String::new());
    }
    let (raw, scale) = if percent && let Some(n) = raw.strip_suffix('%') {
        (n.trim(), 100.)
    } else {
        (raw, 1.)
    };
    let (sign, body) = raw
        .strip_prefix('-')
        .map_or(("", raw.strip_prefix('+').unwrap_or(raw)), |s| ("-", s));
    // A PDF stores a canonical decimal, even for localized fields. Accept
    // that raw value as well when it cannot be a grouped local number.
    let canonical = !body.contains(',')
        && body.split_once('.').is_some_and(|(a, b)| {
            style == 3 || (style == 2 && (a == "0" || a.is_empty() || a.len() > 3 || b.len() != 3))
        });
    let decimal = if matches!(style, 2 | 3) && !canonical {
        ','
    } else {
        '.'
    };
    let group = match style {
        0 => Some(','),
        2 => Some('.'),
        4 => Some(' '),
        _ => None,
    };
    let (whole, fraction) = body.split_once(decimal).unwrap_or((body, ""));
    let digits = |s: &str| s.bytes().all(|b| b.is_ascii_digit());
    let whole = if let Some(group) = group
        && !canonical
        && whole.contains(group)
    {
        let mut groups = whole.split(group);
        let first = groups.next().unwrap_or_default();
        ensure!(
            (1..=3).contains(&first.len())
                && digits(first)
                && groups.all(|s| s.len() == 3 && digits(s)),
            "Invalid thousands grouping"
        );
        whole.replace(group, "")
    } else {
        whole.to_string()
    };
    ensure!(
        digits(&whole) && digits(fraction) && !(whole.is_empty() && fraction.is_empty()),
        "Enter a number using the field’s decimal separator"
    );
    let n = format!("{sign}{whole}.{fraction}").parse::<f64>()? / scale;
    ensure!(n.is_finite(), "Number out of range");
    Ok(n.to_string())
}

impl Event<'_> {
    fn calculate(&mut self, operation: &str, list: &Value) -> Result<()> {
        let items: Vec<&str> = match list {
            Value::Names(names) => names.iter().map(String::as_str).collect(),
            Text(text) => text.split(',').map(str::trim).collect(),
            _ => bail!("Expected a list of field names"),
        };
        ensure!((1..=128).contains(&items.len()), "Invalid field list");
        let mut result: f64 = match operation {
            "PRD" => 1.,
            "MIN" => f64::INFINITY,
            "MAX" => f64::NEG_INFINITY,
            _ => 0.,
        };
        for key in &items {
            let raw = self
                .fields
                .get(*key)
                .context("Unknown or protected field in calculation")?;
            self.budget.charge(raw.len())?;
            let n = if raw.trim().is_empty() || raw == "Off" {
                0.
            } else {
                raw.trim()
                    .parse::<f64>()
                    .context("Expected a numeric field")?
            };
            ensure!(n.is_finite(), "Invalid calculation input");
            result = match operation {
                "SUM" | "AVG" => result + n,
                "PRD" => result * n,
                "MIN" => result.min(n),
                "MAX" => result.max(n),
                _ => bail!("Unsupported calculation"),
            };
        }
        if operation == "AVG" {
            result /= items.len() as f64;
        }
        self.value = Number((result * 1e6).round() / 1e6);
        Ok(())
    }

    fn format_number(&mut self, args: &[Value], percent: bool) -> Result<()> {
        let (places, style, negative, currency, prepend) = match (args, percent) {
            ([places, style, negative, _, currency, prepend], false) => (
                places,
                style,
                index(negative, 3)?,
                currency.text()?,
                prepend.truth(),
            ),
            ([places, style], true) => (places, style, 0, "%".into(), false),
            ([places, style, prepend], true) => (places, style, 0, "%".into(), prepend.truth()),
            _ => bail!("Invalid number formatting arguments"),
        };
        if self.value.text()?.trim().is_empty() {
            return Ok(());
        }
        let number = self.value.finite()? * if percent { 100. } else { 1. };
        let magnitude = fixed(number, index(places, 12)?, index(style, 4)?)?;
        let amount = if prepend {
            currency + magnitude.as_str()
        } else {
            magnitude + currency.as_str()
        };
        self.value = Text(if number < 0. {
            if negative >= 2 {
                format!("({amount})")
            } else {
                format!("-{amount}")
            }
        } else {
            amount
        });
        Ok(())
    }

    pub(super) fn call(&mut self, name: &str, args: &[Value]) -> Result<Value> {
        Ok(match (name, args) {
            ("getField" | "this.getField", [Text(key)]) => {
                if self.fields.contains_key(key.as_str()) {
                    Value::Field(key.clone())
                } else {
                    Value::Null
                }
            }
            ("Number", [v]) => Number(v.number()?),
            ("AFMakeNumber", [v]) => {
                // Some Acrobat producers save decimal commas in /V. Never
                // change the semantics of Number, parseFloat or valueAsString.
                let number = match v {
                    Number(n) => Some(*n),
                    Text(s) => {
                        let normalized = s.trim().replacen(',', ".", 1);
                        normalized[..decimal_len(&normalized)].parse::<f64>().ok()
                    }
                    _ => None,
                };
                number.filter(|n| n.is_finite()).map_or(Value::Null, Number)
            }
            ("AFSpecial_Keystroke", [kind]) if self.name == "Keystroke" => {
                special(&self.value.text()?, index(kind, 3)?)?;
                Undefined
            }
            ("AFSpecial_Format", [kind]) if self.name == "Format" => {
                self.value = Text(special(&self.value.text()?, index(kind, 3)?)?);
                Undefined
            }
            ("String", [v]) => Text(v.text()?),
            ("isNaN", [v]) => Bool(v.number()?.is_nan()),
            ("isFinite", [v]) => Bool(v.number()?.is_finite()),
            ("parseFloat", [v]) => {
                let s = v.text()?;
                let s = s.trim_start();
                Number(s[..decimal_len(s)].parse().unwrap_or(f64::NAN))
            }
            ("parseInt", [v] | [v, Number(10.)]) => {
                let s = v.text()?;
                let s = s.trim_start();
                let n = usize::from(s.starts_with(['-', '+']));
                let end = n + s[n..].bytes().take_while(u8::is_ascii_digit).count();
                Number(s[..end].parse().unwrap_or(f64::NAN))
            }
            ("Math.round", [v]) => {
                let n = v.number()?;
                Number(if n.fract() == -0.5 {
                    n.ceil()
                } else {
                    n.round()
                })
            }
            ("Math.abs", [v]) => Number(v.number()?.abs()),
            ("Math.ceil", [v]) => Number(v.number()?.ceil()),
            ("Math.floor", [v]) => Number(v.number()?.floor()),
            ("Math.sqrt", [v]) => Number(v.number()?.sqrt()),
            ("Math.pow", [a, b]) => Number(a.number()?.powf(b.number()?)),
            ("Math.min" | "Math.max", [head, tail @ ..]) => {
                let mut x = head.finite()?;
                for v in tail {
                    x = if name == "Math.min" {
                        x.min(v.finite()?)
                    } else {
                        x.max(v.finite()?)
                    };
                }
                Number(x)
            }
            ("util.printf", [Text(fmt), v]) => Text(printf(fmt, v)?),
            ("AFSimple_Calculate", [Text(operation), names]) if self.name == "Calculate" => {
                self.calculate(operation, names)?;
                Undefined
            }
            ("AFRange_Validate", [low, min, high, max]) if self.name == "Validate" => {
                if !self.value.text()?.trim().is_empty() {
                    let n = self.value.finite()?;
                    self.accepted &= (!low.truth() || n >= min.finite()?)
                        && (!high.truth() || n <= max.finite()?);
                }
                Undefined
            }
            ("AFNumber_Format" | "AFPercent_Format", _) if self.name == "Format" => {
                self.format_number(args, name == "AFPercent_Format")?;
                Undefined
            }
            ("AFNumber_Keystroke" | "AFPercent_Keystroke", [_, style, ..])
                if self.name == "Keystroke" =>
            {
                self.value = Text(input_number(
                    &self.value.text()?,
                    index(style, 4)?,
                    name == "AFPercent_Keystroke",
                )?);
                Undefined
            }
            ("AFDate_FormatEx" | "AFDate_KeystrokeEx", [Text(format)])
                if matches!(self.name, "Format" | "Keystroke") =>
            {
                ensure!((1..=40).contains(&format.len()), "Invalid date format");
                let raw = self.value.text()?;
                if !raw.trim().is_empty() {
                    let date = crate::form_data::parse_date(format, &raw)
                        .with_context(|| format!("Enter the date as {format}"))?;
                    self.value = Text(crate::form_data::format_date(format, date));
                }
                Undefined
            }
            // Acrobat validators often alert before setting rc. Never display
            // PDF-controlled prompts, even if the script rejects the value.
            ("app.alert", _) if matches!(self.name, "Validate" | "Keystroke") => Undefined,
            _ => bail!("Unsupported form function arguments or event"),
        })
    }
}
