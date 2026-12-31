//! Simple arithmetic typed into the quick search: `+ - * / ^`, percentages, parentheses, decimals with a dot or a comma, and unit
//! conversions ("100 miles to km"). An `=` in front or behind is fine. Pure: nothing leaves the machine.

/// A query longer than this is not a sum (it also bounds how deep the parentheses can go).
const MAX_CHARS: usize = 100;

/// The answer to `query` when it is a calculation, written with a comma if the query used one. `None` for everything else, a number
/// on its own included, and for what has no answer worth showing (a division by zero, a number too large to be exact).
pub fn answer(query: &str) -> Option<String> {
    let query = query.trim();
    let query = query.strip_prefix('=').or_else(|| query.strip_suffix('=')).unwrap_or(query).trim();
    if query.len() > MAX_CHARS {
        return None;
    }
    if let Some(converted) = convert(query) {
        return Some(converted);
    }
    let (v, operations) = evaluate(query)?;
    if operations == 0 {
        return None;
    }
    write(v, query.contains(','))
}

/// The value of a whole expression, and how many operations it had.
fn evaluate(text: &str) -> Option<(f64, u32)> {
    if !text.bytes().all(|b| b.is_ascii_digit() || b" .,+-*/^%()".contains(&b)) {
        return None;
    }
    let mut p = Parser { rest: text.as_bytes(), operations: 0, percent: false };
    let v = p.sum()?;
    p.peek().is_none().then_some((v, p.operations))
}

/// What a unit measures: only units of one kind turn into each other.
#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Length,
    Mass,
    Volume,
    Speed,
    Data,
    Time,
    Area,
    Temperature,
}

/// The names of a unit (the first is the one the answer is written with), what it measures, and how many of the kind's base unit it
/// is, with the shift a temperature has. `GB` counts in thousands and `GiB` in 1024s, as the standard has it.
type Unit = (&'static [&'static str], Kind, f64, f64);

const UNITS: &[Unit] = &[
    (&["mm", "millimeter", "millimeters", "millimetre", "millimetres"], Kind::Length, 0.001, 0.),
    (&["cm", "centimeter", "centimeters", "centimetre", "centimetres"], Kind::Length, 0.01, 0.),
    (&["m", "meter", "meters", "metre", "metres"], Kind::Length, 1., 0.),
    (&["km", "kilometer", "kilometers", "kilometre", "kilometres"], Kind::Length, 1000., 0.),
    (&["in", "inch", "inches"], Kind::Length, 0.0254, 0.),
    (&["ft", "foot", "feet"], Kind::Length, 0.3048, 0.),
    (&["yd", "yard", "yards"], Kind::Length, 0.9144, 0.),
    (&["mi", "mile", "miles"], Kind::Length, 1609.344, 0.),
    (&["nmi", "nautical miles", "nautical mile"], Kind::Length, 1852., 0.),
    (&["mg", "milligram", "milligrams"], Kind::Mass, 1e-6, 0.),
    (&["g", "gram", "grams"], Kind::Mass, 0.001, 0.),
    (&["kg", "kilogram", "kilograms", "kilo", "kilos"], Kind::Mass, 1., 0.),
    (&["t", "ton", "tons", "tonne", "tonnes"], Kind::Mass, 1000., 0.),
    (&["oz", "ounce", "ounces"], Kind::Mass, 0.028349523125, 0.),
    (&["lb", "lbs", "pound", "pounds"], Kind::Mass, 0.45359237, 0.),
    (&["ml", "milliliter", "milliliters", "millilitre", "millilitres"], Kind::Volume, 0.001, 0.),
    (&["cl"], Kind::Volume, 0.01, 0.),
    (&["l", "liter", "liters", "litre", "litres"], Kind::Volume, 1., 0.),
    (&["gal", "gallon", "gallons"], Kind::Volume, 3.785411784, 0.),
    (&["m/s"], Kind::Speed, 1., 0.),
    (&["km/h", "kmh", "kph"], Kind::Speed, 1. / 3.6, 0.),
    (&["mph"], Kind::Speed, 0.44704, 0.),
    (&["kn", "knot", "knots"], Kind::Speed, 1852. / 3600., 0.),
    (&["bit", "bits"], Kind::Data, 0.125, 0.),
    (&["B", "byte", "bytes"], Kind::Data, 1., 0.),
    (&["KB"], Kind::Data, 1e3, 0.),
    (&["MB"], Kind::Data, 1e6, 0.),
    (&["GB"], Kind::Data, 1e9, 0.),
    (&["TB"], Kind::Data, 1e12, 0.),
    (&["KiB"], Kind::Data, 1024., 0.),
    (&["MiB"], Kind::Data, 1048576., 0.),
    (&["GiB"], Kind::Data, 1073741824., 0.),
    (&["TiB"], Kind::Data, 1099511627776., 0.),
    (&["ms", "millisecond", "milliseconds"], Kind::Time, 0.001, 0.),
    (&["s", "sec", "second", "seconds"], Kind::Time, 1., 0.),
    (&["min", "minute", "minutes"], Kind::Time, 60., 0.),
    (&["h", "hour", "hours"], Kind::Time, 3600., 0.),
    (&["days", "day", "d"], Kind::Time, 86400., 0.),
    (&["weeks", "week"], Kind::Time, 604800., 0.),
    (&["m²", "m2"], Kind::Area, 1., 0.),
    (&["km²", "km2"], Kind::Area, 1e6, 0.),
    (&["ft²", "ft2"], Kind::Area, 0.09290304, 0.),
    (&["ha", "hectare", "hectares"], Kind::Area, 1e4, 0.),
    (&["acres", "acre"], Kind::Area, 4046.8564224, 0.),
    (&["°C", "c", "celsius"], Kind::Temperature, 1., 273.15),
    (&["°F", "f", "fahrenheit"], Kind::Temperature, 5. / 9., 273.15 - 32. * 5. / 9.),
    (&["K", "kelvin"], Kind::Temperature, 1., 0.),
];

fn unit(name: &str) -> Option<&'static Unit> {
    let name = name.trim().to_lowercase();
    UNITS.iter().find(|(names, ..)| names.iter().any(|n| n.to_lowercase() == name))
}

/// "100 miles to km" (also with "in"): the amount in the other unit, with that unit behind it. The amount may be a sum of its own.
fn convert(query: &str) -> Option<String> {
    // (every place the word stands is tried from the back: "5 in in cm" has "in" as a unit as well)
    let lower = query.to_ascii_lowercase();
    let (from, to) = [" to ", " in "].iter().find_map(|word| {
        // (ASCII letters only: lower-casing the others may change a text's length, and the places are used in `query`)
        lower.rmatch_indices(word).find_map(|(at, _)| Some((&query[..at], unit(&query[at + word.len()..])?)))
    })?;
    // the unit starts at the first letter, or at the degree sign
    let split = from.find(|c: char| c.is_alphabetic() || c == '°')?;
    let (amount, from) = (evaluate(from[..split].trim())?.0, unit(&from[split..])?);
    let ((_, kind, size, shift), (names, to_kind, to_size, to_shift)) = (from, to);
    if kind != to_kind {
        return None;
    }
    let base = amount * size + shift;
    let v = (base - to_shift) / to_size;
    // (what is left of two numbers that cancel out is rounding: 32 °F is 0 °C)
    let v = if (base - to_shift).abs() < 1e-12 * base.abs().max(1e-300) { 0.0 } else { v };
    let v = if *kind == Kind::Temperature { (v * 1e6).round() / 1e6 } else { v };
    Some(format!("{} {}", write(v, query.contains(','))?, names[0]))
}

struct Parser<'a> {
    rest: &'a [u8],
    /// Operators between two values (a sign is not one): without any there is nothing to calculate.
    operations: u32,
    /// The value read last was a percentage on its own: "200 + 10%" adds a tenth of the 200, as pocket calculators do.
    percent: bool,
}

impl Parser<'_> {
    /// The next character that is not a space.
    fn peek(&mut self) -> Option<u8> {
        while let [b' ', rest @ ..] = self.rest {
            self.rest = rest;
        }
        self.rest.first().copied()
    }

    fn take(&mut self) {
        self.rest = &self.rest[1..];
    }

    fn sum(&mut self) -> Option<f64> {
        let mut v = self.product()?;
        // (two percentages are added as they are: 10% + 10% is 20%)
        let of_percent = self.percent;
        while let Some(op @ (b'+' | b'-')) = self.peek() {
            self.take();
            self.operations += 1;
            let mut w = self.product()?;
            if self.percent && !of_percent {
                w *= v;
            }
            if op == b'-' {
                w = -w;
            }
            let r = v + w;
            // Treat tiny rounding errors as zero (0.1+0.2-0.3). Without a cap, a difference of one byte
            // between two sizes over a terabyte also came out as zero.
            let rounding = (1e-12 * v.abs().max(w.abs())).min(1e-9);
            v = if r.abs() < rounding { 0.0 } else { r };
            self.percent = false;
        }
        Some(v)
    }

    fn product(&mut self) -> Option<f64> {
        let mut v = self.value()?;
        while let Some(op @ (b'*' | b'/')) = self.peek() {
            self.take();
            self.operations += 1;
            let w = self.value()?;
            self.percent = false;
            if op == b'*' {
                v *= w;
            } else if w == 0.0 {
                return None;
            } else {
                v /= w;
            }
        }
        Some(v)
    }

    /// A value with the power it is raised to and a percent sign behind it. The signs before it stay outside the power: -2^2 is -4.
    fn value(&mut self) -> Option<f64> {
        let v = self.signed()?;
        self.percent = false;
        if self.peek() == Some(b'%') {
            self.take();
            self.percent = true;
            return Some(v / 100.0);
        }
        Some(v)
    }

    fn power(&mut self) -> Option<f64> {
        let v = self.plain()?;
        if self.peek() != Some(b'^') {
            return Some(v);
        }
        self.take();
        self.operations += 1;
        // (from the right: 2^3^2 is 2^9)
        Some(v.powf(self.signed()?))
    }

    fn signed(&mut self) -> Option<f64> {
        match self.peek()? {
            b'+' => {
                self.take();
                self.signed()
            }
            b'-' => {
                self.take();
                self.signed().map(|v| -v)
            }
            _ => self.power(),
        }
    }

    /// A number or a sum in parentheses.
    fn plain(&mut self) -> Option<f64> {
        match self.peek()? {
            b'(' => {
                self.take();
                let v = self.sum()?;
                if self.peek() != Some(b')') {
                    return None;
                }
                self.take();
                Some(v)
            }
            _ => {
                let len = self.rest.iter().take_while(|b| b.is_ascii_digit() || matches!(b, b'.' | b',')).count();
                let (number, rest) = self.rest.split_at(len);
                self.rest = rest;
                // a second separator ("1.000,5") does not parse: what was meant is not guessed
                std::str::from_utf8(number).ok()?.replace(',', ".").parse().ok()
            }
        }
    }
}

/// Twelve significant digits without trailing zeros (whole numbers in full).
fn write(v: f64, comma: bool) -> Option<String> {
    if !v.is_finite() || v.abs() >= 1e15 {
        return None;
    }
    if v == 0.0 {
        return Some("0".to_string());
    }
    let decimals = (11 - v.abs().log10().floor() as i32).clamp(0, 30) as usize;
    let mut s = format!("{v:.decimals$}");
    if s.contains('.') {
        s.truncate(s.trim_end_matches('0').trim_end_matches('.').len());
    }
    Some(if comma { s.replace('.', ",") } else { s })
}

#[cfg(test)]
mod tests {
    use super::answer;

    #[test]
    fn calculations() {
        for (query, expected) in [
            ("2+2*3", "8"),
            ("(2+2)*3", "12"),
            (" 10 / 4 ", "2.5"),
            ("10-2-3", "5"),
            ("100/10/5", "2"),
            ("-3+5", "2"),
            ("2*-3", "-6"),
            ("2--3", "5"),
            ("((1+2))*(3+4)", "21"),
            ("1,5+1", "2,5"),
            (".5+1", "1.5"),
            ("0.1+0.2", "0.3"),
            ("0.1+0.2-0.3", "0"),
            ("0.3-0.2-0.1", "0"),
            ("0.7%-0.007", "0"),
            ("1.1*100000-110000", "0"),
            ("5-5", "0"),
            ("1/3", "0.333333333333"),
            ("100000*100000", "10000000000"),
            ("1/10000000", "0.0000001"),
            ("=2+2", "4"),
            ("2+2 =", "4"),
            ("240 * 15%", "36"),
            ("200 + 10%", "220"),
            ("200 - 10%", "180"),
            ("100 + 10% + 10%", "121"),
            ("10% + 10%", "0.2"),
            ("200 + 10% * 2", "200.2"),
            ("100 + (10%)", "100.1"),
            ("2^10", "1024"),
            ("-2^2", "-4"),
            ("2^3^2", "512"),
            ("2^-1", "0.5"),
        ] {
            assert_eq!(answer(query).as_deref(), Some(expected), "{query}");
        }
    }

    #[test]
    fn small_differences_between_large_numbers_survive_subtraction() {
        for (query, expected) in [
            ("1099511627777-1099511627776", "1"),
            ("1099511627776-1099511627777", "-1"),
            ("999999999999999.125-999999999999999", "0.125"),
            ("999999999999999.125+0-999999999999999", "0.125"),
            ("2^40+1-2^40", "1"),
            ("1/(1099511627777-1099511627776)", "1"),
            ("1099511627777-1099511627776 B to bits", "8 bit"),
        ] {
            assert_eq!(answer(query).as_deref(), Some(expected), "{query}");
        }
    }

    #[test]
    fn units() {
        for (query, expected) in [
            ("100 miles to km", "160.9344 km"),
            ("100 Miles to KM", "160.9344 km"),
            ("100 MILES TO KM", "160.9344 km"),
            ("100 miles IN km", "160.9344 km"),
            ("=5 ft in cm", "152.4 cm"),
            ("5 in in cm", "12.7 cm"),
            ("5 in to cm", "12.7 cm"),
            ("12.7 cm in in", "5 in"),
            ("5+3 kg to lb", "17.6369809748 lb"),
            ("2,5 kg to g", "2500 g"),
            ("1,5 km to mi", "0,932056788356 mi"),
            ("32 f to c", "0 °C"),
            ("20°C to F", "68 °F"),
            ("-40 c to f", "-40 °F"),
            ("0 K to c", "-273.15 °C"),
            ("1 GiB to MB", "1073.741824 MB"),
            ("100 km/h to mph", "62.1371192237 mph"),
            ("90 min in h", "1.5 h"),
        ] {
            assert_eq!(answer(query).as_deref(), Some(expected), "{query}");
        }
        for query in ["5 kg to km", "5 to 10", "km to mi", "guide to go", "5 apples to kg", "notes in c", "10 kg to", "İstanbul to m", "5 kg to lb to"] {
            assert_eq!(answer(query), None, "{query}");
        }
    }

    #[test]
    fn what_is_not_a_calculation_has_no_answer() {
        for query in ["", "42", "-5", "(5)", "3,5", "2+", "*2", "(2+3", "2+3)", "()", "2 3", "2(3)", "2**3", "1.000,5+1", "1/0", "1/(1-1)", "10000000000*10000000", "notepad", "7-zip", "*.psd", "50%", "=", "=5", "100% real", "%", "5%5", "2^", "0^-1"] {
            assert_eq!(answer(query), None, "{query}");
        }
        assert_eq!(answer(&"(".repeat(10_000)), None);
    }
}
