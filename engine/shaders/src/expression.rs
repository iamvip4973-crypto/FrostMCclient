//! Sums, comparisons and functions: in `#if` lines, and in the values that a pack works out itself (`uniform.float.x=...`).

use std::collections::HashMap;

/// A number, or up to four of them. What is true is 1.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Value {
    pub parts: [f32; 4],
    pub len: u8,
}

impl From<f32> for Value {
    fn from(v: f32) -> Self {
        Self { parts: [v, 0.0, 0.0, 0.0], len: 1 }
    }
}

impl From<bool> for Value {
    fn from(v: bool) -> Self {
        f32::from(u8::from(v)).into()
    }
}

impl<const N: usize> From<[f32; N]> for Value {
    fn from(v: [f32; N]) -> Self {
        Self { parts: std::array::from_fn(|i| v.get(i).copied().unwrap_or(0.0)), len: N.min(4) as u8 }
    }
}

impl Value {
    fn is_true(self) -> bool {
        self.parts[0] != 0.0
    }

    fn each(self, f: impl Fn(f32) -> f32) -> Self {
        Self { parts: self.parts.map(f), len: self.len }
    }

    /// A single number counts for all parts of the other side.
    fn with(self, other: Self, f: impl Fn(f32, f32) -> f32) -> Self {
        let at = |v: Self, i: usize| if v.len == 1 { v.parts[0] } else { v.parts[i] };
        let len = self.len.max(other.len);
        Self { parts: std::array::from_fn(|i| if i < usize::from(len) { f(at(self, i), at(other, i)) } else { 0.0 }), len }
    }
}

#[derive(Clone, Debug, PartialEq)]
enum Token {
    Number(f32),
    Name(String),
    Sign(&'static str),
}

const SIGNS: [&str; 19] = ["||", "&&", "==", "!=", "<=", ">=", "<<", ">>", "<", ">", "+", "-", "*", "/", "%", "!", "(", ")", ","];
/// From loose to tight.
const LEVELS: [&[&str]; 6] = [&["||"], &["&&"], &["==", "!="], &["<", ">", "<=", ">="], &["+", "-"], &["*", "/", "%"]];
/// A pack that nests deeper than this is broken, or wants to break something.
const DEEPEST: u32 = 200;

fn tokens(text: &str) -> Option<Vec<Token>> {
    let mut out = Vec::new();
    let mut rest = text.trim_start();
    while let Some(first) = rest.chars().next() {
        let len = if first.is_ascii_digit() || first == '.' {
            let len = rest.find(|c: char| !c.is_ascii_alphanumeric() && c != '.').unwrap_or(rest.len());
            let word = &rest[..len];
            let number = match word.strip_prefix("0x") {
                Some(hex) => i64::from_str_radix(hex, 16).ok()? as f32,
                None => word.trim_end_matches(['f', 'F', 'l', 'L', 'u', 'U']).parse().ok()?,
            };
            out.push(Token::Number(number));
            len
        } else if first.is_ascii_alphabetic() || first == '_' {
            let len = rest.find(|c: char| !c.is_ascii_alphanumeric() && c != '_' && c != '.').unwrap_or(rest.len());
            out.push(Token::Name(rest[..len].to_owned()));
            len
        } else {
            let sign = SIGNS.into_iter().find(|s| rest.starts_with(s))?;
            out.push(Token::Sign(sign));
            sign.len()
        };
        rest = rest[len..].trim_start();
    }
    Some(out)
}

#[derive(Clone, Debug)]
enum Node {
    Number(f32),
    Name(String),
    Not(Box<Node>),
    Pair(&'static str, Box<[Node; 2]>),
    /// The number tells calls apart that remember something.
    Call(String, Vec<Node>, usize),
}

#[derive(Clone, Debug)]
pub struct Expression(Node);

/// What `smooth` had last, by its number.
#[derive(Debug, Default)]
pub struct Memory {
    smooth: HashMap<usize, f32>,
    /// Seconds since the last time.
    pub passed: f32,
    seed: u32,
}

impl Memory {
    /// 0 up to 1.
    fn random(&mut self) -> f32 {
        self.seed = self.seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        (self.seed >> 8) as f32 / (1 << 24) as f32
    }
}

struct Parser {
    tokens: std::iter::Peekable<std::vec::IntoIter<Token>>,
    calls: usize,
    depth: u32,
}

impl Parser {
    fn takes(&mut self, sign: &str) -> bool {
        self.tokens.next_if(|t| matches!(t, Token::Sign(s) if *s == sign)).is_some()
    }

    fn level(&mut self, level: usize) -> Option<Node> {
        let Some(signs) = LEVELS.get(level) else {
            return self.single();
        };
        let mut left = self.level(level + 1)?;
        while let Some(sign) = signs.iter().find(|s| self.takes(s)) {
            left = Node::Pair(sign, Box::new([left, self.level(level + 1)?]));
        }
        Some(left)
    }

    fn single(&mut self) -> Option<Node> {
        self.depth += 1;
        if self.depth > DEEPEST {
            return None;
        }
        let node = match self.tokens.next()? {
            Token::Number(n) => Node::Number(n),
            Token::Sign("!") => Node::Not(Box::new(self.single()?)),
            Token::Sign("+") => self.single()?,
            Token::Sign("-") => Node::Pair("-", Box::new([Node::Number(0.0), self.single()?])),
            Token::Sign("(") => {
                let inside = self.level(0)?;
                self.takes(")").then_some(inside)?
            }
            Token::Sign(_) => return None,
            Token::Name(name) if self.takes("(") => {
                let mut inside = Vec::new();
                while !self.takes(")") {
                    if !inside.is_empty() && !self.takes(",") {
                        return None;
                    }
                    inside.push(self.level(0)?);
                }
                self.calls += 1;
                let mut number = self.calls;
                // A plain number in front names the memory, so that several calls can share it.
                if name == "smooth"
                    && inside.len() > 1
                    && let Node::Number(id) = inside[0]
                {
                    inside.remove(0);
                    number = id as usize | 1 << 31;
                }
                Node::Call(name, inside, number)
            }
            Token::Name(name) => Node::Name(name),
        };
        self.depth -= 1;
        Some(node)
    }
}

impl Expression {
    /// `calls` counts through all expressions of a pack.
    pub fn parse(text: &str, calls: &mut usize) -> Option<Self> {
        let mut parser = Parser { tokens: tokens(text)?.into_iter().peekable(), calls: *calls, depth: 0 };
        let node = parser.level(0)?;
        *calls = parser.calls;
        parser.tokens.next().is_none().then_some(Self(node))
    }

    /// `None` for a name or function that nobody knows.
    pub fn value(&self, names: &dyn Fn(&str) -> Option<Value>, memory: &mut Memory) -> Option<Value> {
        value(&self.0, names, memory)
    }
}

fn value(node: &Node, names: &dyn Fn(&str) -> Option<Value>, memory: &mut Memory) -> Option<Value> {
    Some(match node {
        Node::Number(n) => (*n).into(),
        Node::Name(name) => return named(name, names),
        Node::Not(inside) => (!value(inside, names, memory)?.is_true()).into(),
        Node::Pair(sign, sides) => {
            let left = value(&sides[0], names, memory)?;
            match (*sign, left.is_true()) {
                ("&&", false) => return Some(false.into()),
                ("||", true) => return Some(true.into()),
                _ => {}
            }
            let right = value(&sides[1], names, memory)?;
            let [a, b] = [left.parts[0], right.parts[0]];
            match *sign {
                "&&" | "||" => right.is_true().into(),
                "==" => (left.parts == right.parts).into(),
                "!=" => (left.parts != right.parts).into(),
                "<" => (a < b).into(),
                ">" => (a > b).into(),
                "<=" => (a <= b).into(),
                ">=" => (a >= b).into(),
                "+" => left.with(right, |a, b| a + b),
                "-" => left.with(right, |a, b| a - b),
                "*" => left.with(right, |a, b| a * b),
                "/" => left.with(right, |a, b| a / b),
                _ => left.with(right, |a, b| a % b),
            }
        }
        Node::Call(name, inside, number) => {
            if name == "if" {
                // Only the answer that counts is worked out.
                let (pairs, other) = inside.as_chunks::<2>();
                for [condition, result] in pairs {
                    if value(condition, names, memory)?.is_true() {
                        return value(result, names, memory);
                    }
                }
                return value(other.first()?, names, memory);
            }
            let inside: Vec<Value> = inside.iter().map(|n| value(n, names, memory)).collect::<Option<_>>()?;
            return call(name, &inside, *number, memory);
        }
    })
}

fn named(name: &str, names: &dyn Fn(&str) -> Option<Value>) -> Option<Value> {
    match name {
        "pi" => return Some(std::f32::consts::PI.into()),
        "true" => return Some(true.into()),
        "false" => return Some(false.into()),
        _ => {}
    }
    names(name).or_else(|| {
        let (whole, part) = name.rsplit_once('.')?;
        let part = ["xyzw", "rgba", "stpq", "0123"].iter().find_map(|all| all.find(part).filter(|_| part.len() == 1))?;
        Some(names(whole)?.parts[part].into())
    })
}

fn call(name: &str, inside: &[Value], number: usize, memory: &mut Memory) -> Option<Value> {
    let all = |i: usize| inside.get(i).copied();
    let one = |i: usize| all(i).map(|v| v.parts[0]);
    let first = all(0);
    let single: Option<fn(f32) -> f32> = match name {
        "torad" | "radians" => Some(f32::to_radians),
        "todeg" | "degrees" => Some(f32::to_degrees),
        "sin" => Some(f32::sin),
        "cos" => Some(f32::cos),
        "tan" => Some(f32::tan),
        "asin" => Some(f32::asin),
        "acos" => Some(f32::acos),
        "exp" => Some(f32::exp),
        "exp2" => Some(f32::exp2),
        "exp10" => Some(|v| 10_f32.powf(v)),
        "log2" => Some(f32::log2),
        "log10" => Some(f32::log10),
        "sqrt" => Some(f32::sqrt),
        "abs" => Some(f32::abs),
        "sign" | "signum" => Some(|v| if v == 0.0 { 0.0 } else { v.signum() }),
        "floor" => Some(f32::floor),
        "ceil" => Some(f32::ceil),
        "frac" => Some(|v| v - v.floor()),
        _ => None,
    };
    if let Some(f) = single {
        return first.map(|v| v.each(f));
    }
    let most = |f: fn(f32, f32) -> f32| inside.iter().copied().reduce(|a, b| a.with(b, f));
    Some(match name {
        "atan" if inside.len() == 1 => one(0)?.atan().into(),
        "atan" | "atan2" => one(0)?.atan2(one(1)?).into(),
        "pow" => one(0)?.powf(one(1)?).into(),
        "log" if inside.len() == 1 => one(0)?.ln().into(),
        "log" => one(1)?.log(one(0)?).into(),
        "min" => most(f32::min)?,
        "max" => most(f32::max)?,
        "clamp" => first?.with(all(1)?, f32::max).with(all(2)?, f32::min),
        "mix" => first?.with(all(2)?, |a, t| a * (1.0 - t)).with(all(1)?.with(all(2)?, |b, t| b * t), |a, b| a + b),
        "edge" => (one(1)? >= one(0)?).into(),
        "fmod" => (one(0)? - one(1)? * (one(0)? / one(1)?).floor()).into(),
        "random" => (one(0).unwrap_or(0.0) + memory.random() * (one(1).unwrap_or(1.0) - one(0).unwrap_or(0.0))).into(),
        "randomInt" => {
            let (low, high) = (one(0).unwrap_or(0.0), one(1).unwrap_or(16_777_216.0));
            (low + memory.random() * (high - low)).floor().into()
        }
        "between" => (one(0)? >= one(1)? && one(0)? <= one(2)?).into(),
        "equals" => ((one(0)? - one(1)?).abs() <= one(2)?).into(),
        "in" => inside.iter().skip(1).any(|v| Some(v.parts[0]) == one(0)).into(),
        "vec2" => [one(0)?, one(1)?].into(),
        "vec3" => [one(0)?, one(1)?, one(2)?].into(),
        "vec4" => [one(0)?, one(1)?, one(2)?, one(3)?].into(),
        "smooth" => {
            let target = one(0)?;
            let up = one(1).unwrap_or(1.0);
            let down = one(2).unwrap_or(up);
            let last = *memory.smooth.get(&number).unwrap_or(&target);
            // Half of the way in this many ticks.
            let half = if target > last { up } else { down } * 0.05;
            let now = if half <= 0.0 { target } else { target + (last - target) * (-memory.passed / half).exp2() };
            memory.smooth.insert(number, now);
            now.into()
        }
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn work_out(text: &str) -> Option<Vec<f32>> {
        let names = |n: &str| match n {
            "two" => Some(2.0.into()),
            "place" => Some([1.0, 2.0, 3.0].into()),
            _ => None,
        };
        let value = Expression::parse(text, &mut 0)?.value(&names, &mut Memory::default())?;
        Some(value.parts[..value.len.into()].to_vec())
    }

    #[test]
    fn sums_have_their_usual_order() {
        for (text, result) in [
            ("1 + 2 * 3 - 4 / two", 5.0),
            ("-(two - 5) % 2", 1.0),
            ("!(1 > 2) && two >= 2.0f || nobody", 1.0),
            ("if(two == 1, nobody, place.y == 2, 7, 9)", 7.0),
            ("clamp(place.0, 2, 3) + max(1, 4, two)", 6.0),
            ("in(two, 1, 2) + between(3, 1, 2)", 1.0),
        ] {
            assert_eq!(work_out(text), Some(vec![result]), "{text}");
        }
        assert_eq!(work_out("vec2(1, two) * 3"), Some(vec![3.0, 6.0]));
        for wrong in ["", "1 +", "(1", "nobody", "1 2", "no(1)", "$", &"(".repeat(100_000)] {
            assert_eq!(work_out(wrong), None);
        }
    }

    #[test]
    fn smooth_goes_half_of_the_way_in_its_time() {
        let smooth = Expression::parse("smooth(goal, 20)", &mut 0).unwrap();
        let mut memory = Memory { passed: 1.0, ..Memory::default() };
        let mut at = |goal: f32| smooth.value(&move |_| Some(goal.into()), &mut memory).unwrap().parts[0];
        assert_eq!([at(0.0), at(8.0), at(8.0)], [0.0, 4.0, 6.0]);
    }
}
