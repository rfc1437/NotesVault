//! The Bases formula / filter language: values, parser and evaluator.
use jiff::Span;
use jiff::civil::{Date, DateTime};
use std::collections::HashMap;

// ---------------- values ----------------

#[derive(Clone, Debug)]
pub enum Value {
    Null,
    Bool(bool),
    Num(f64),
    Str(String),
    /// date (and whether it carries a time of day)
    Date(DateTime, bool),
    Dur(Span),
    List(Vec<Value>),
    /// link target and optional display text
    Link(String, Option<String>),
    /// a file of the vault (row index)
    File(usize),
    Obj(Vec<(String, Value)>),
}

impl Value {
    pub fn truthy(&self) -> bool {
        match self {
            Value::Null => false,
            Value::Bool(b) => *b,
            Value::Num(n) => *n != 0.0 && !n.is_nan(),
            Value::Str(s) => !s.is_empty(),
            Value::List(l) => !l.is_empty(),
            Value::Obj(o) => !o.is_empty(),
            _ => true,
        }
    }
    pub fn is_empty(&self) -> bool {
        match self {
            Value::Null => true,
            Value::Str(s) => s.is_empty(),
            Value::List(l) => l.is_empty(),
            Value::Obj(o) => o.is_empty(),
            _ => false,
        }
    }
    pub fn type_name(&self) -> &'static str {
        match self {
            Value::Null => "null",
            Value::Bool(_) => "boolean",
            Value::Num(_) => "number",
            Value::Str(_) => "string",
            Value::Date(..) => "date",
            Value::Dur(_) => "duration",
            Value::List(_) => "list",
            Value::Link(..) => "link",
            Value::File(_) => "file",
            Value::Obj(_) => "object",
        }
    }
    pub fn num(&self) -> Option<f64> {
        match self {
            Value::Num(n) => Some(*n),
            Value::Bool(b) => Some(if *b { 1.0 } else { 0.0 }),
            Value::Str(s) => s.trim().parse().ok(),
            _ => None,
        }
    }
}

pub fn fmt_num(n: f64) -> String {
    if n.fract() == 0.0 && n.abs() < 1e15 {
        format!("{}", n as i64)
    } else {
        let s = format!("{:.6}", n);
        s.trim_end_matches('0').trim_end_matches('.').to_string()
    }
}

pub fn fmt_date(d: &DateTime, time: bool) -> String {
    if time {
        d.strftime("%Y-%m-%d %H:%M").to_string()
    } else {
        d.date().strftime("%Y-%m-%d").to_string()
    }
}

pub fn fmt_dur(s: &Span) -> String {
    let parts = [
        (s.get_years() as i64, "year"),
        (s.get_months() as i64, "month"),
        (s.get_weeks() as i64, "week"),
        (s.get_days() as i64, "day"),
        (s.get_hours() as i64, "hour"),
        (s.get_minutes(), "minute"),
        (s.get_seconds(), "second"),
    ];
    let out: Vec<String> = parts
        .iter()
        .filter(|(n, _)| *n != 0)
        .map(|(n, u)| format!("{n} {u}{}", if n.abs() == 1 { "" } else { "s" }))
        .collect();
    if out.is_empty() {
        "0 seconds".into()
    } else {
        out.join(" ")
    }
}

/// "1M", "2 days", "-3h", "1 week 2d", "1.5h" -> Span
///
/// A duration has one sign, written once before its first part ("-1h 30m" is 90 minutes
/// back). A later part may repeat it ("-1h -30m"); one that says otherwise ("1h -30m"), and
/// a sign written twice ("--2h"), is no duration: a Span has no parts that pull apart.
///
/// A fraction is taken where it is exact: of a week, day, hour or minute in whole seconds
/// (a day being 24 hours), of a year in whole months. Any other fraction (of a month, of a
/// second, a third of a minute) and any count out of range is no duration.
pub fn parse_duration(s: &str) -> Option<Span> {
    const SECS: [i64; 7] = [0, 0, 604_800, 86_400, 3_600, 60, 1];
    // years, months, weeks, days, hours, minutes, seconds
    let mut u = [0i64; 7];
    let mut any = false;
    let mut negative = None;
    let mut rest = s.trim();
    while !rest.is_empty() {
        let (signed, r) = match rest.strip_prefix('-') {
            Some(r) => (Some(true), r),
            None => rest
                .strip_prefix('+')
                .map_or((None, rest), |r| (Some(false), r)),
        };
        let neg = signed.or(negative).unwrap_or(false);
        if negative.is_some_and(|n| n != neg) {
            return None;
        }
        negative = Some(neg);
        let sign = if neg { -1 } else { 1 };
        let r = r.trim_start();
        let numlen = r
            .find(|c: char| !c.is_ascii_digit() && c != '.')
            .unwrap_or(r.len());
        let (int, frac) = r[..numlen].split_once('.').unwrap_or((&r[..numlen], ""));
        if int.is_empty() && frac.is_empty() {
            return None;
        }
        let frac = frac.trim_end_matches('0');
        if frac.len() > 18 {
            return None;
        }
        let int: i64 = if int.is_empty() { 0 } else { int.parse().ok()? };
        let (num, den): (i128, i128) = if frac.is_empty() {
            (0, 1)
        } else {
            (frac.parse().ok()?, 10i128.pow(frac.len() as u32))
        };
        let r2 = r[numlen..].trim_start();
        let ulen = r2.find(|c: char| !c.is_alphabetic()).unwrap_or(r2.len());
        let slot = match &r2[..ulen] {
            "y" | "year" | "years" => 0,
            "M" | "month" | "months" => 1,
            "w" | "week" | "weeks" => 2,
            "d" | "day" | "days" => 3,
            "h" | "hour" | "hours" => 4,
            "m" | "minute" | "minutes" => 5,
            "s" | "second" | "seconds" => 6,
            _ => return None,
        };
        u[slot] = u[slot].checked_add(sign * int)?;
        if num != 0 {
            // the fraction, in the smaller units it is exactly
            let (whole, first) = if slot == 0 {
                (num * 12, 1)
            } else {
                (num * SECS[slot] as i128, slot + 1)
            };
            if slot == 1 || whole % den != 0 {
                return None;
            }
            let mut left = (whole / den) as i64; // less than a year's months or a week's seconds
            for j in first..7 {
                let per = if slot == 0 { 1 } else { SECS[j] };
                u[j] = u[j].checked_add(sign * (left / per))?;
                left %= per;
            }
        }
        any = true;
        rest = r2[ulen..].trim_start_matches([',', ' ']);
    }
    if !any {
        return None;
    }
    Span::new()
        .try_years(u[0])
        .ok()?
        .try_months(u[1])
        .ok()?
        .try_weeks(u[2])
        .ok()?
        .try_days(u[3])
        .ok()?
        .try_hours(u[4])
        .ok()?
        .try_minutes(u[5])
        .ok()?
        .try_seconds(u[6])
        .ok()
}

/// Where a value stands when rows, groups or a list are sorted: one order over all values,
/// whatever their types. Numbers and text that starts with one ("2", "10", "11a") by the
/// number, then dates, durations, other text; empty values last.
/// `<` and `>` in a formula are `Env::compare` and stay undefined between unlike values.
// ponytail: only a leading number is read as one ("ch 2" > "ch 10"); chunked natural order if that is missed
#[derive(Clone, Debug)]
pub enum SortKey {
    /// the number and the lower-cased text after it
    Num(f64, String),
    Date(DateTime),
    /// seconds, a month being 30 days and a year 365
    Dur(f64),
    Text(String),
    Empty,
}

impl Ord for SortKey {
    fn cmp(&self, o: &Self) -> std::cmp::Ordering {
        let rank = |k: &SortKey| match k {
            SortKey::Num(..) => 0,
            SortKey::Date(_) => 1,
            SortKey::Dur(_) => 2,
            SortKey::Text(_) => 3,
            SortKey::Empty => 4,
        };
        match (self, o) {
            (SortKey::Num(a, x), SortKey::Num(b, y)) => a.total_cmp(b).then_with(|| x.cmp(y)),
            (SortKey::Date(a), SortKey::Date(b)) => a.cmp(b),
            (SortKey::Dur(a), SortKey::Dur(b)) => a.total_cmp(b),
            (SortKey::Text(a), SortKey::Text(b)) => a.cmp(b),
            _ => rank(self).cmp(&rank(o)),
        }
    }
}
impl PartialOrd for SortKey {
    fn partial_cmp(&self, o: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(o))
    }
}
impl PartialEq for SortKey {
    fn eq(&self, o: &Self) -> bool {
        self.cmp(o).is_eq()
    }
}
impl Eq for SortKey {}

pub fn sort_key(ix: &Index, v: &Value) -> SortKey {
    if v.is_empty() {
        return SortKey::Empty;
    }
    let text = match v {
        Value::Date(d, _) => return SortKey::Date(*d),
        Value::Dur(s) => {
            let secs = [
                (s.get_years() as f64, 31_536_000.0),
                (s.get_months() as f64, 2_592_000.0),
                (s.get_weeks() as f64, 604_800.0),
                (s.get_days() as f64, 86_400.0),
                (s.get_hours() as f64, 3_600.0),
                (s.get_minutes() as f64, 60.0),
                (s.get_seconds() as f64, 1.0),
                (s.get_milliseconds() as f64, 1e-3),
                (s.get_microseconds() as f64, 1e-6),
                (s.get_nanoseconds() as f64, 1e-9),
            ];
            return SortKey::Dur(secs.iter().map(|(n, per)| n * per).sum());
        }
        // + 0.0: -0 is 0. NaN is no number and sorts as the text it shows
        Value::Num(n) if !n.is_nan() => return SortKey::Num(n + 0.0, String::new()),
        v => display(ix, v),
    };
    let t = text.trim();
    if let Some(n) = t.parse::<f64>().ok().filter(|n| n.is_finite()) {
        return SortKey::Num(n + 0.0, String::new());
    }
    if let Some((d, _)) = parse_date(t) {
        return SortKey::Date(d);
    }
    // a leading number: sign, digits, a point with digits after it
    let b = t.as_bytes();
    let digits = |from: usize| b[from..].iter().take_while(|c| c.is_ascii_digit()).count();
    let sign = usize::from(matches!(b.first(), Some(b'-' | b'+')));
    let mut end = sign + digits(sign);
    if end > sign && b.get(end) == Some(&b'.') && digits(end + 1) > 0 {
        end += 1 + digits(end + 1);
    }
    match t[..end].parse::<f64>() {
        Ok(n) if end > sign && n.is_finite() => SortKey::Num(n + 0.0, t[end..].to_lowercase()),
        _ => SortKey::Text(t.to_lowercase()),
    }
}

/// Parse "2025-01-01", "2025-01-01 12:00", "2025-01-01T12:00:00", "2025-01-01 12:00:00.250".
///
/// The whole text is the date: a time is hours, minutes and seconds with their fraction,
/// after one `T` or spaces, and nothing follows it but a `Z`, which changes nothing (the time
/// is taken as it is written, as before).
// ponytail: a time with a UTC offset ("12:00+02:00") is no date here rather than one that is
// two hours off; convert to local time through jiff::Timestamp if such notes turn up
pub fn parse_date(s: &str) -> Option<(DateTime, bool)> {
    let s = s.trim();
    let d: Date = s.get(..10)?.parse().ok()?;
    let rest = &s[10..];
    if rest.is_empty() {
        return Some((d.to_datetime(jiff::civil::Time::midnight()), false));
    }
    let t = rest
        .strip_prefix('T')
        .or_else(|| rest.strip_prefix(' ').map(str::trim_start))?;
    let t = t.strip_suffix('Z').unwrap_or(t);
    if t.is_empty()
        || !t.starts_with(|c: char| c.is_ascii_digit())
        || t.contains(|c: char| !c.is_ascii_digit() && c != ':' && c != '.')
    {
        return None;
    }
    Some((d.to_datetime(t.parse().ok()?), true))
}

/// moment.js style format tokens -> text
pub fn format_date(d: &DateTime, fmt: &str) -> String {
    const TOKENS: [(&str, &str); 16] = [
        ("YYYY", "%Y"),
        ("MMMM", "%B"),
        ("dddd", "%A"),
        ("MMM", "%b"),
        ("ddd", "%a"),
        ("YY", "%y"),
        ("MM", "%m"),
        ("DD", "%d"),
        ("HH", "%H"),
        ("hh", "%I"),
        ("mm", "%M"),
        ("ss", "%S"),
        ("M", "%-m"),
        ("D", "%-d"),
        ("H", "%-H"),
        ("A", "%p"),
    ];
    let mut out = String::new();
    let mut i = 0;
    'outer: while i < fmt.len() {
        for (t, f) in TOKENS {
            if fmt[i..].starts_with(t) {
                out.push_str(&d.strftime(f).to_string());
                i += t.len();
                continue 'outer;
            }
        }
        let c = fmt[i..].chars().next().unwrap();
        if c == '%' {
            out.push_str("%%");
        } else {
            out.push(c);
        }
        i += c.len_utf8();
    }
    // the pass above already produced final text for tokens; literal % were escaped for nothing
    out.replace("%%", "%")
}

/// The local time: what is computed from it holds for a day at least (`today()`; what
/// reads the time of day says so itself, `clock::read`).
pub fn now_local() -> DateTime {
    crate::clock::read(crate::clock::Reads::Day);
    crate::clock::now().datetime()
}

// ---------------- parser ----------------

#[derive(Clone, Debug)]
pub enum Expr {
    Lit(Value),
    Ident(String),
    Member(Box<Expr>, String),
    Index(Box<Expr>, Box<Expr>),
    Call(Box<Expr>, Vec<Expr>),
    Unary(char, Box<Expr>),
    Bin(&'static str, Box<Expr>, Box<Expr>),
    List(Vec<Expr>),
}

#[derive(Clone, Debug, PartialEq)]
enum Tok {
    Num(f64),
    Str(String),
    Id(String),
    Op(&'static str),
}

const OPS: [&str; 22] = [
    "==", "!=", "<=", ">=", "&&", "||", "+", "-", "*", "/", "%", "(", ")", "[", "]", ",", ".", "!",
    "<", ">", "{", "}",
];

fn lex(s: &str) -> Result<Vec<Tok>, String> {
    let mut out = vec![];
    let b: Vec<char> = s.chars().collect();
    let mut i = 0;
    while i < b.len() {
        let c = b[i];
        if c.is_whitespace() {
            i += 1;
        } else if c.is_ascii_digit() {
            let st = i;
            while i < b.len()
                && (b[i].is_ascii_digit()
                    || (b[i] == '.' && i + 1 < b.len() && b[i + 1].is_ascii_digit()))
            {
                i += 1;
            }
            out.push(Tok::Num(
                b[st..i]
                    .iter()
                    .collect::<String>()
                    .parse()
                    .map_err(|_| "bad number")?,
            ));
        } else if c == '"' || c == '\'' {
            let q = c;
            i += 1;
            let mut s = String::new();
            while i < b.len() && b[i] != q {
                if b[i] == '\\' && i + 1 < b.len() {
                    i += 1;
                }
                s.push(b[i]);
                i += 1;
            }
            if i >= b.len() {
                return Err("unclosed string".into());
            }
            i += 1;
            out.push(Tok::Str(s));
        } else if c.is_alphabetic() || c == '_' || c == '$' {
            let st = i;
            while i < b.len() && (b[i].is_alphanumeric() || b[i] == '_' || b[i] == '$') {
                i += 1;
            }
            out.push(Tok::Id(b[st..i].iter().collect()));
        } else {
            let rest: String = b[i..b.len().min(i + 2)].iter().collect();
            let op = OPS
                .iter()
                .find(|o| rest.starts_with(**o))
                .ok_or_else(|| format!("unexpected '{c}'"))?;
            out.push(Tok::Op(op));
            i += op.chars().count();
        }
    }
    Ok(out)
}

struct P {
    t: Vec<Tok>,
    i: usize,
}

impl P {
    fn peek(&self) -> Option<&Tok> {
        self.t.get(self.i)
    }
    fn eat(&mut self, op: &str) -> bool {
        if self.peek()
            == Some(&Tok::Op(
                OPS.iter().find(|o| **o == op).copied().unwrap_or(""),
            ))
        {
            self.i += 1;
            true
        } else {
            false
        }
    }
    fn expect(&mut self, op: &str) -> Result<(), String> {
        if self.eat(op) {
            Ok(())
        } else {
            Err(format!("expected '{op}'"))
        }
    }
    fn bin(&mut self, level: usize) -> Result<Expr, String> {
        const LEVELS: [&[&str]; 6] = [
            &["||"],
            &["&&"],
            &["==", "!="],
            &["<", ">", "<=", ">="],
            &["+", "-"],
            &["*", "/", "%"],
        ];
        if level == LEVELS.len() {
            return self.unary();
        }
        let mut lhs = self.bin(level + 1)?;
        loop {
            let op = match self.peek() {
                Some(Tok::Op(o)) if LEVELS[level].contains(o) => *o,
                _ => break,
            };
            self.i += 1;
            let rhs = self.bin(level + 1)?;
            lhs = Expr::Bin(op, Box::new(lhs), Box::new(rhs));
        }
        Ok(lhs)
    }
    fn unary(&mut self) -> Result<Expr, String> {
        if self.eat("!") {
            return Ok(Expr::Unary('!', Box::new(self.unary()?)));
        }
        if self.eat("-") {
            return Ok(Expr::Unary('-', Box::new(self.unary()?)));
        }
        self.postfix()
    }
    fn args(&mut self, close: &str) -> Result<Vec<Expr>, String> {
        let mut a = vec![];
        if self.eat(close) {
            return Ok(a);
        }
        loop {
            a.push(self.bin(0)?);
            if self.eat(close) {
                return Ok(a);
            }
            self.expect(",")?;
        }
    }
    fn postfix(&mut self) -> Result<Expr, String> {
        let mut e = self.primary()?;
        loop {
            if self.eat(".") {
                match self.peek().cloned() {
                    Some(Tok::Id(n)) => {
                        self.i += 1;
                        e = Expr::Member(Box::new(e), n);
                    }
                    _ => return Err("expected a name after '.'".into()),
                }
            } else if self.eat("(") {
                e = Expr::Call(Box::new(e), self.args(")")?);
            } else if self.eat("[") {
                let ix = self.bin(0)?;
                self.expect("]")?;
                e = Expr::Index(Box::new(e), Box::new(ix));
            } else {
                return Ok(e);
            }
        }
    }
    fn primary(&mut self) -> Result<Expr, String> {
        let t = self.peek().cloned().ok_or("unexpected end")?;
        self.i += 1;
        Ok(match t {
            Tok::Num(n) => Expr::Lit(Value::Num(n)),
            Tok::Str(s) => Expr::Lit(Value::Str(s)),
            Tok::Id(id) => match id.as_str() {
                "true" => Expr::Lit(Value::Bool(true)),
                "false" => Expr::Lit(Value::Bool(false)),
                "null" => Expr::Lit(Value::Null),
                _ => Expr::Ident(id),
            },
            Tok::Op("(") => {
                let e = self.bin(0)?;
                self.expect(")")?;
                e
            }
            Tok::Op("[") => Expr::List(self.args("]")?),
            Tok::Op(o) => return Err(format!("unexpected '{o}'")),
        })
    }
}

pub fn parse(s: &str) -> Result<Expr, String> {
    let mut p = P { t: lex(s)?, i: 0 };
    let e = p.bin(0)?;
    if p.i < p.t.len() {
        return Err("unexpected text after the expression".into());
    }
    Ok(e)
}

// ---------------- evaluation ----------------

/// One file of the vault as Bases sees it.
#[derive(Clone, Debug, Default)]
pub struct Row {
    /// The file itself: its path in the vault as the system has it. Whatever acts on the
    /// file (open it, edit it, undo an edit) means it by this.
    pub rel: std::path::PathBuf,
    /// The path as it is shown, and as formulas and links see it: `/` between the parts on
    /// every system, in valid text. Two files can share it (`A\B.md` in the vault and `B.md`
    /// in the folder `A`, names that are no UTF-8): it names no file.
    pub path: String,
    pub name: String,
    pub basename: String,
    pub folder: String,
    pub ext: String,
    pub size: f64,
    pub ctime: Option<DateTime>,
    pub mtime: Option<DateTime>,
    pub tags: Vec<String>,
    pub links: Vec<String>,
    pub embeds: Vec<String>,
    pub props: Vec<(String, Value)>,
    /// the same properties as the note's front matter has them: what an edit starts from,
    /// and what undo puts back (`props` shows less: `1.0` is 1 there, `"~"` is ~)
    pub source: Vec<(String, crate::props::Val)>,
}

impl Row {
    /// Whether this row says what `other` says. `props` is read from `source` alone, so it
    /// is not compared (a value of a property is no value to compare: `Value` has spans of
    /// time, which compare only by what they mean).
    pub fn same(&self, other: &Row) -> bool {
        self.rel == other.rel
            && self.path == other.path
            && self.name == other.name
            && self.basename == other.basename
            && self.folder == other.folder
            && self.ext == other.ext
            && self.size.to_bits() == other.size.to_bits()
            && self.ctime == other.ctime
            && self.mtime == other.mtime
            && self.tags == other.tags
            && self.links == other.links
            && self.embeds == other.embeds
            && self.source == other.source
    }
}

/// Everything a formula can look at. A copy of it shares its rows and lookups with the
/// original (a row changed in place in one is a new row there: `Arc::make_mut`), so that
/// an index that a thread still computes with is copied in microseconds, not milliseconds.
#[derive(Clone)]
pub struct Index {
    pub rows: Vec<std::sync::Arc<Row>>,
    /// where a row is found by its path, its file, its name (they stand as long as the rows'
    /// paths do: a row is changed in place only for the same file)
    find: std::sync::Arc<Find>,
    /// which index this is: another number for every index made or changed (`stamp`)
    stamp: u64,
}

/// The lookups of an index.
struct Find {
    by_path: HashMap<String, usize>,
    by_rel: HashMap<std::path::PathBuf, usize>,
    by_name: HashMap<String, usize>,
}

/// The stamp of the next index (`Index::stamp`): none is given twice while the program runs.
static STAMPS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);

fn next_stamp() -> u64 {
    STAMPS.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
}

impl Index {
    pub fn new(rows: Vec<Row>) -> Self {
        let mut by_path = HashMap::new();
        let mut by_name = HashMap::new();
        let by_rel = rows
            .iter()
            .enumerate()
            .map(|(i, r)| (r.rel.clone(), i))
            .collect();
        for (i, r) in rows.iter().enumerate() {
            by_path.insert(r.path.to_lowercase(), i);
            let no_ext = if r.ext == "md" {
                r.path[..r.path.len() - 3].to_lowercase()
            } else {
                r.path.to_lowercase()
            };
            by_path.entry(no_ext).or_insert(i);
            by_name.entry(r.basename.to_lowercase()).or_insert(i);
            by_name.entry(r.name.to_lowercase()).or_insert(i);
        }
        Index {
            rows: rows.into_iter().map(std::sync::Arc::new).collect(),
            find: std::sync::Arc::new(Find {
                by_path,
                by_rel,
                by_name,
            }),
            stamp: next_stamp(),
        }
    }
    /// Which index this is: two indexes with one stamp hold the same rows, and an index whose
    /// rows change takes another (`restamp`). What is computed from an index is kept by it.
    pub fn stamp(&self) -> u64 {
        self.stamp
    }
    /// Its rows were changed in place: it is another index now.
    pub fn restamp(&mut self) {
        self.stamp = next_stamp();
    }
    /// link text ("Note", "folder/Note", "pic.png") -> row
    pub fn resolve(&self, target: &str) -> Option<usize> {
        let t = Self::target_key(target);
        self.find
            .by_path
            .get(&t)
            .or_else(|| self.find.by_name.get(&t))
            .copied()
    }
    /// what a link names, as `resolve` looks it up: no brackets, alias or heading, in lower case
    pub fn target_key(target: &str) -> String {
        let t = target
            .trim()
            .trim_start_matches("[[")
            .trim_end_matches("]]");
        t.split(['|', '#'])
            .next()
            .unwrap_or("")
            .trim()
            .to_lowercase()
    }
    /// the row of this very file
    pub fn rel_index(&self, rel: &std::path::Path) -> Option<usize> {
        self.find.by_rel.get(rel).copied()
    }
}

pub struct Env<'a> {
    pub ix: &'a Index,
    pub row: usize,
    pub this: Option<usize>,
    pub formulas: &'a [(String, Result<Expr, String>)],
    pub vars: Vec<(String, Value)>,
    pub depth: u8,
}

fn err<T>(m: impl Into<String>) -> Result<T, String> {
    Err(m.into())
}

impl Env<'_> {
    pub fn eval(&mut self, e: &Expr) -> Result<Value, String> {
        Ok(match e {
            Expr::Lit(v) => v.clone(),
            Expr::List(items) => Value::List(
                items
                    .iter()
                    .map(|x| self.eval(x))
                    .collect::<Result<_, _>>()?,
            ),
            Expr::Ident(n) => self.ident(n)?,
            Expr::Member(obj, name) => {
                let o = self.eval(obj)?;
                self.member(&o, name)?
            }
            Expr::Index(obj, ix) => {
                let o = self.eval(obj)?;
                let i = self.eval(ix)?;
                match (&o, &i) {
                    (Value::List(l), Value::Num(n)) => {
                        let n = *n as i64;
                        let k = if n < 0 { l.len() as i64 + n } else { n };
                        l.get(k as usize).cloned().unwrap_or(Value::Null)
                    }
                    (_, Value::Str(s)) => self.member(&o, s)?,
                    _ => Value::Null,
                }
            }
            Expr::Unary('!', x) => Value::Bool(!self.eval(x)?.truthy()),
            Expr::Unary(_, x) => match self.eval(x)? {
                Value::Num(n) => Value::Num(-n),
                Value::Dur(s) => Value::Dur(s.negate()),
                v => return err(format!("cannot negate a {}", v.type_name())),
            },
            Expr::Bin("&&", a, b) => {
                let l = self.eval(a)?;
                if !l.truthy() { l } else { self.eval(b)? }
            }
            Expr::Bin("||", a, b) => {
                let l = self.eval(a)?;
                if l.truthy() { l } else { self.eval(b)? }
            }
            Expr::Bin(op, a, b) => {
                let l = self.eval(a)?;
                let r = self.eval(b)?;
                self.binop(op, l, r)?
            }
            Expr::Call(callee, args) => self.call(callee, args)?,
        })
    }

    fn ident(&mut self, n: &str) -> Result<Value, String> {
        if let Some((_, v)) = self.vars.iter().rev().find(|(k, _)| k == n) {
            return Ok(v.clone());
        }
        Ok(match n {
            "file" => Value::File(self.row),
            "this" => self.this.map(Value::File).unwrap_or(Value::Null),
            "note" => Value::Obj(self.ix.rows[self.row].props.clone()),
            "formula" => Value::Obj(vec![("\u{1}formula".into(), Value::Null)]),
            _ => self.note_prop(self.row, n),
        })
    }

    fn note_prop(&self, row: usize, n: &str) -> Value {
        self.ix.rows[row]
            .props
            .iter()
            .find(|(k, _)| k == n)
            .map(|(_, v)| v.clone())
            .unwrap_or(Value::Null)
    }

    pub fn formula(&mut self, name: &str) -> Result<Value, String> {
        if self.depth > 20 {
            return err("formula refers to itself");
        }
        let Some((_, f)) = self.formulas.iter().find(|(k, _)| k == name) else {
            return Ok(Value::Null);
        };
        let f = f.as_ref().map_err(|e| e.clone())?;
        self.depth += 1;
        let r = self.eval(f);
        self.depth -= 1;
        r
    }

    fn file_field(&mut self, i: usize, name: &str) -> Result<Value, String> {
        let r = &self.ix.rows[i];
        Ok(match name {
            "name" => Value::Str(r.name.clone()),
            "basename" => Value::Str(r.basename.clone()),
            "path" => Value::Str(r.path.clone()),
            "folder" => Value::Str(r.folder.clone()),
            "ext" => Value::Str(r.ext.clone()),
            "size" => Value::Num(r.size),
            "ctime" => r.ctime.map(|d| Value::Date(d, true)).unwrap_or(Value::Null),
            "mtime" => r.mtime.map(|d| Value::Date(d, true)).unwrap_or(Value::Null),
            "tags" => Value::List(r.tags.iter().map(|t| Value::Str(t.clone())).collect()),
            "links" => Value::List(
                r.links
                    .iter()
                    .map(|t| Value::Link(t.clone(), None))
                    .collect(),
            ),
            "embeds" => Value::List(
                r.embeds
                    .iter()
                    .map(|t| Value::Link(t.clone(), None))
                    .collect(),
            ),
            "properties" => Value::Obj(r.props.clone()),
            "file" => Value::File(i),
            "backlinks" => {
                let ix = self.ix;
                let me = i;
                Value::List(
                    ix.rows
                        .iter()
                        .enumerate()
                        .filter(|(j, o)| {
                            *j != me && o.links.iter().any(|l| ix.resolve(l) == Some(me))
                        })
                        .map(|(j, _)| Value::Link(ix.rows[j].path.clone(), None))
                        .collect(),
                )
            }
            _ => Value::Null,
        })
    }

    fn member(&mut self, o: &Value, name: &str) -> Result<Value, String> {
        Ok(match o {
            Value::File(i) => self.file_field(*i, name)?,
            Value::Obj(fields) if fields.first().is_some_and(|(k, _)| k == "\u{1}formula") => {
                self.formula(name)?
            }
            Value::Obj(fields) => fields
                .iter()
                .find(|(k, _)| k == name)
                .map(|(_, v)| v.clone())
                .unwrap_or(Value::Null),
            Value::Str(s) if name == "length" => Value::Num(s.chars().count() as f64),
            Value::List(l) if name == "length" => Value::Num(l.len() as f64),
            Value::Date(d, _) => match name {
                "year" => Value::Num(d.year() as f64),
                "month" => Value::Num(d.month() as f64),
                "day" => Value::Num(d.day() as f64),
                "hour" => Value::Num(d.hour() as f64),
                "minute" => Value::Num(d.minute() as f64),
                "second" => Value::Num(d.second() as f64),
                "millisecond" => Value::Num((d.subsec_nanosecond() / 1_000_000) as f64),
                _ => Value::Null,
            },
            Value::Link(t, _) => match self.ix.resolve(t) {
                Some(i) => self.file_field(i, name)?,
                None => Value::Null,
            },
            _ => Value::Null,
        })
    }

    fn file_of(&self, v: &Value) -> Option<usize> {
        match v {
            Value::File(i) => Some(*i),
            Value::Link(t, _) | Value::Str(t) => self.ix.resolve(t),
            _ => None,
        }
    }

    pub fn equal(&self, a: &Value, b: &Value) -> bool {
        match (a, b) {
            (Value::Null, Value::Null) => true,
            (Value::Null, x) | (x, Value::Null) => x.is_empty(),
            (Value::Num(x), Value::Num(y)) => x == y,
            (Value::Bool(x), Value::Bool(y)) => x == y,
            (Value::Str(x), Value::Str(y)) => x == y,
            (Value::Date(x, _), Value::Date(y, _)) => x == y,
            (Value::List(x), Value::List(y)) => {
                x.len() == y.len() && x.iter().zip(y).all(|(p, q)| self.equal(p, q))
            }
            (Value::Link(..) | Value::File(_), Value::Link(..) | Value::File(_)) => {
                match (self.file_of(a), self.file_of(b)) {
                    (Some(x), Some(y)) => x == y,
                    _ => matches!((a, b), (Value::Link(x, _), Value::Link(y, _)) if x == y),
                }
            }
            (Value::Link(t, _), Value::Str(s)) | (Value::Str(s), Value::Link(t, _)) => t == s,
            (Value::Num(n), Value::Str(s)) | (Value::Str(s), Value::Num(n)) => {
                s.trim().parse::<f64>().ok() == Some(*n)
            }
            _ => false,
        }
    }

    pub fn compare(&self, a: &Value, b: &Value) -> Option<std::cmp::Ordering> {
        match (a, b) {
            (Value::Date(x, _), Value::Date(y, _)) => Some(x.cmp(y)),
            (Value::Date(x, _), Value::Str(s)) => parse_date(s).map(|(y, _)| x.cmp(&y)),
            (Value::Str(s), Value::Date(y, _)) => parse_date(s).map(|(x, _)| x.cmp(y)),
            (Value::Str(x), Value::Str(y)) => {
                match (x.trim().parse::<f64>(), y.trim().parse::<f64>()) {
                    (Ok(p), Ok(q)) => p.partial_cmp(&q),
                    _ => Some(x.to_lowercase().cmp(&y.to_lowercase())),
                }
            }
            (Value::Dur(x), Value::Dur(y)) => x
                .compare((y, jiff::SpanRelativeTo::days_are_24_hours()))
                .ok(),
            _ => match (a.num(), b.num()) {
                (Some(x), Some(y)) => x.partial_cmp(&y),
                _ => None,
            },
        }
    }

    fn binop(&mut self, op: &str, l: Value, r: Value) -> Result<Value, String> {
        use std::cmp::Ordering::*;
        Ok(match op {
            "==" => Value::Bool(self.equal(&l, &r)),
            "!=" => Value::Bool(!self.equal(&l, &r)),
            "<" | ">" | "<=" | ">=" => {
                let c = self.compare(&l, &r);
                Value::Bool(match (op, c) {
                    (_, None) => false,
                    ("<", Some(o)) => o == Less,
                    (">", Some(o)) => o == Greater,
                    ("<=", Some(o)) => o != Greater,
                    (_, Some(o)) => o != Less,
                })
            }
            "+" | "-" => match (&l, &r) {
                (Value::Date(d, t), _)
                    if matches!(r, Value::Dur(_))
                        || matches!(&r, Value::Str(x) if parse_duration(x).is_some()) =>
                {
                    let span = match &r {
                        Value::Dur(x) => *x,
                        Value::Str(x) => parse_duration(x).unwrap_or_default(),
                        _ => Span::new(),
                    };
                    let span = if op == "-" { span.negate() } else { span };
                    let has_time = *t
                        || span.get_hours() != 0
                        || span.get_minutes() != 0
                        || span.get_seconds() != 0;
                    Value::Date(d.checked_add(span).map_err(|e| e.to_string())?, has_time)
                }
                (Value::Date(a, _), Value::Date(b, _)) if op == "-" => {
                    Value::Dur(a.since(*b).map_err(|e| e.to_string())?)
                }
                (Value::Dur(a), Value::Dur(b)) => Value::Dur(
                    if op == "+" {
                        a.checked_add(*b)
                    } else {
                        a.checked_sub(*b)
                    }
                    .map_err(|e| e.to_string())?,
                ),
                (Value::Str(_), _) | (_, Value::Str(_))
                    if op == "+"
                        && (l.num().is_none()
                            || r.num().is_none()
                            || matches!(l, Value::Str(_)) && matches!(r, Value::Str(_))) =>
                {
                    Value::Str(format!("{}{}", display(self.ix, &l), display(self.ix, &r)))
                }
                (Value::List(a), Value::List(b)) if op == "+" => {
                    Value::List(a.iter().chain(b).cloned().collect())
                }
                _ => match (l.num(), r.num()) {
                    (Some(x), Some(y)) => Value::Num(if op == "+" { x + y } else { x - y }),
                    _ => Value::Null,
                },
            },
            _ => match (l.num(), r.num()) {
                (Some(x), Some(y)) => Value::Num(match op {
                    "*" => x * y,
                    "/" => x / y,
                    _ => x % y,
                }),
                _ => Value::Null,
            },
        })
    }

    fn call(&mut self, callee: &Expr, args: &[Expr]) -> Result<Value, String> {
        match callee {
            Expr::Ident(f) => self.global(f, args),
            Expr::Member(obj, m) => {
                let o = self.eval(obj)?;
                self.method(&o, m, args)
            }
            _ => err("this cannot be called"),
        }
    }

    fn argv(&mut self, args: &[Expr]) -> Result<Vec<Value>, String> {
        args.iter().map(|a| self.eval(a)).collect()
    }

    fn global(&mut self, f: &str, args: &[Expr]) -> Result<Value, String> {
        if f == "if" {
            let c = self.eval(args.first().ok_or("if() needs a condition")?)?;
            return if c.truthy() {
                args.get(1).map_or(Ok(Value::Null), |a| self.eval(a))
            } else {
                args.get(2).map_or(Ok(Value::Null), |a| self.eval(a))
            };
        }
        let a = self.argv(args)?;
        let s0 = || a.first().map(|v| display(self.ix, v)).unwrap_or_default();
        Ok(match f {
            "now" => {
                crate::clock::read(crate::clock::Reads::Second);
                Value::Date(now_local(), true)
            }
            "today" => Value::Date(
                now_local()
                    .date()
                    .to_datetime(jiff::civil::Time::midnight()),
                false,
            ),
            "date" => match a.first() {
                Some(Value::Date(d, t)) => Value::Date(*d, *t),
                _ => parse_date(&s0())
                    .map(|(d, t)| Value::Date(d, t))
                    .unwrap_or(Value::Null),
            },
            "duration" => parse_duration(&s0()).map(Value::Dur).unwrap_or(Value::Null),
            "number" => match a.first() {
                Some(Value::Date(d, _)) => Value::Num(
                    d.to_zoned(jiff::tz::TimeZone::system())
                        .map(|z| z.timestamp().as_millisecond() as f64)
                        .unwrap_or(0.0),
                ),
                Some(v) => v.num().map(Value::Num).unwrap_or(Value::Null),
                None => Value::Null,
            },
            "list" => match a.into_iter().next() {
                Some(Value::List(l)) => Value::List(l),
                Some(Value::Null) | None => Value::List(vec![]),
                Some(v) => Value::List(vec![v]),
            },
            "link" | "image" => match a.first() {
                Some(Value::File(i)) => Value::Link(
                    self.ix.rows[*i].path.clone(),
                    a.get(1).map(|d| display(self.ix, d)),
                ),
                _ => Value::Link(s0(), a.get(1).map(|d| display(self.ix, d))),
            },
            "file" => self
                .ix
                .resolve(&s0())
                .map(Value::File)
                .unwrap_or(Value::Null),
            "max" | "min" => {
                let nums: Vec<f64> = a.iter().filter_map(|v| v.num()).collect();
                if nums.is_empty() {
                    Value::Null
                } else {
                    Value::Num(if f == "max" {
                        nums.iter().cloned().fold(f64::MIN, f64::max)
                    } else {
                        nums.iter().cloned().fold(f64::MAX, f64::min)
                    })
                }
            }
            "random" => Value::Num(
                (std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .unwrap()
                    .subsec_nanos()
                    % 1_000_000) as f64
                    / 1_000_000.0,
            ),
            "icon" | "html" | "escapeHTML" => Value::Str(s0()),
            _ => return err(format!("unknown function {f}()")),
        })
    }

    /// list.map / filter / reduce: the argument is evaluated per element with `value` and `index`
    fn per_item(&mut self, l: &[Value], m: &str, args: &[Expr]) -> Result<Value, String> {
        let body = args
            .first()
            .ok_or_else(|| format!("{m}() needs an expression"))?;
        let mut acc = if m == "reduce" {
            args.get(1)
                .map(|a| self.eval(a))
                .transpose()?
                .unwrap_or(Value::Null)
        } else {
            Value::Null
        };
        let mut out = vec![];
        for (i, v) in l.iter().enumerate() {
            self.vars.push(("value".into(), v.clone()));
            self.vars.push(("index".into(), Value::Num(i as f64)));
            self.vars.push(("acc".into(), acc.clone()));
            let r = self.eval(body);
            self.vars.truncate(self.vars.len() - 3);
            let r = r?;
            match m {
                "map" => out.push(r),
                "filter" => {
                    if r.truthy() {
                        out.push(v.clone())
                    }
                }
                _ => acc = r,
            }
        }
        Ok(if m == "reduce" { acc } else { Value::List(out) })
    }

    fn method(&mut self, o: &Value, m: &str, args: &[Expr]) -> Result<Value, String> {
        if let Value::List(l) = o
            && matches!(m, "map" | "filter" | "reduce")
        {
            return self.per_item(l, m, args);
        }
        let a = self.argv(args)?;
        let s = |i: usize| a.get(i).map(|v| display(self.ix, v)).unwrap_or_default();
        let n = |i: usize| a.get(i).and_then(|v| v.num());
        // methods every value has
        match m {
            "isTruthy" => return Ok(Value::Bool(o.truthy())),
            "isType" => return Ok(Value::Bool(o.type_name() == s(0).to_lowercase())),
            "toString" => return Ok(Value::Str(display(self.ix, o))),
            "isEmpty" => return Ok(Value::Bool(o.is_empty())),
            _ => {}
        }
        Ok(match o {
            Value::File(i) => {
                let r = &self.ix.rows[*i];
                match m {
                    "hasTag" => Value::Bool(a.iter().any(|t| {
                        let t = display(self.ix, t).trim_start_matches('#').to_lowercase();
                        r.tags.iter().any(|x| {
                            let x = x.trim_start_matches('#').to_lowercase();
                            x == t || x.starts_with(&format!("{t}/"))
                        })
                    })),
                    "inFolder" => Value::Bool({
                        let f = s(0).trim_matches('/').to_lowercase();
                        let mine = r.folder.to_lowercase();
                        f.is_empty() || mine == f || mine.starts_with(&format!("{f}/"))
                    }),
                    "hasLink" => {
                        let target = a.first().and_then(|v| self.file_of(v));
                        Value::Bool(r.links.iter().any(|l| match target {
                            Some(t) => self.ix.resolve(l) == Some(t),
                            None => l.eq_ignore_ascii_case(&s(0)),
                        }))
                    }
                    "hasProperty" => Value::Bool(r.props.iter().any(|(k, _)| *k == s(0))),
                    "asLink" => Value::Link(r.path.clone(), a.first().map(|d| display(self.ix, d))),
                    _ => return err(format!("files have no {m}()")),
                }
            }
            Value::Str(x) => match m {
                "contains" => Value::Bool(x.contains(&s(0))),
                "containsAll" => Value::Bool(a.iter().all(|v| x.contains(&display(self.ix, v)))),
                "containsAny" => Value::Bool(a.iter().any(|v| x.contains(&display(self.ix, v)))),
                "startsWith" => Value::Bool(x.starts_with(&s(0))),
                "endsWith" => Value::Bool(x.ends_with(&s(0))),
                "lower" => Value::Str(x.to_lowercase()),
                "upper" => Value::Str(x.to_uppercase()),
                "title" => Value::Str(
                    x.split(' ')
                        .map(|w| {
                            let mut c = w.chars();
                            c.next()
                                .map(|f| f.to_uppercase().collect::<String>() + c.as_str())
                                .unwrap_or_default()
                        })
                        .collect::<Vec<_>>()
                        .join(" "),
                ),
                "trim" => Value::Str(x.trim().to_string()),
                "replace" => Value::Str(x.replace(&s(0), &s(1))),
                "repeat" => {
                    let times = n(0).unwrap_or(0.0).max(0.0) as usize; // NaN is 0, infinity the largest count
                    match x.len().checked_mul(times) {
                        Some(len) if len <= MAX_TEXT => Value::Str(x.repeat(times)),
                        _ => {
                            return err(format!(
                                "repeat() would make a text of more than {MAX_TEXT} bytes"
                            ));
                        }
                    }
                }
                "reverse" => Value::Str(x.chars().rev().collect()),
                "slice" => {
                    let c: Vec<char> = x.chars().collect();
                    let (st, en) = slice_range(c.len(), n(0), n(1));
                    Value::Str(c[st..en].iter().collect())
                }
                "split" => Value::List(
                    x.split(s(0).as_str())
                        .map(|p| Value::Str(p.to_string()))
                        .collect(),
                ),
                _ => match parse_date(x) {
                    Some((d, t)) => return self.method(&Value::Date(d, t), m, args),
                    None => return err(format!("text has no {m}()")),
                },
            },
            Value::Num(x) => match m {
                "abs" => Value::Num(x.abs()),
                "ceil" => Value::Num(x.ceil()),
                "floor" => Value::Num(x.floor()),
                "round" => {
                    let p = 10f64.powi(n(0).unwrap_or(0.0) as i32);
                    let r = (x * p).round() / p;
                    // more places than a number has leave it as it is, fewer than it has leave nothing
                    Value::Num(if r.is_finite() || !x.is_finite() {
                        r
                    } else if p > 1.0 {
                        *x
                    } else {
                        0.0
                    })
                }
                "toFixed" => match n(0).unwrap_or(0.0).trunc() {
                    places if (0.0..=MAX_PLACES).contains(&places) => {
                        Value::Str(format!("{:.*}", places as usize, x))
                    }
                    _ => return err(format!("toFixed() takes 0 to {MAX_PLACES} decimal places")),
                },
                _ => return err(format!("numbers have no {m}()")),
            },
            Value::Date(d, t) => match m {
                "date" => Value::Date(d.date().to_datetime(jiff::civil::Time::midnight()), false),
                "time" => Value::Str(d.strftime("%H:%M:%S").to_string()),
                "format" => Value::Str(format_date(d, &s(0))),
                "relative" => Value::Str(relative(d)),
                "year" | "month" | "day" => self.member(o, m)?,
                _ => {
                    let _ = t;
                    return err(format!("dates have no {m}()"));
                }
            },
            Value::List(l) => match m {
                "contains" => Value::Bool(l.iter().any(|v| {
                    self.equal(v, a.first().unwrap_or(&Value::Null)) || display(self.ix, v) == s(0)
                })),
                "containsAll" => Value::Bool(a.iter().all(|x| l.iter().any(|v| self.equal(v, x)))),
                "containsAny" => Value::Bool(a.iter().any(|x| l.iter().any(|v| self.equal(v, x)))),
                "join" => Value::Str(
                    l.iter()
                        .map(|v| display(self.ix, v))
                        .collect::<Vec<_>>()
                        .join(&s(0)),
                ),
                "reverse" => Value::List(l.iter().rev().cloned().collect()),
                "flat" => Value::List(
                    l.iter()
                        .flat_map(|v| {
                            if let Value::List(x) = v {
                                x.clone()
                            } else {
                                vec![v.clone()]
                            }
                        })
                        .collect(),
                ),
                "unique" => {
                    let mut out: Vec<Value> = vec![];
                    for v in l {
                        if !out.iter().any(|x| self.equal(x, v)) {
                            out.push(v.clone());
                        }
                    }
                    Value::List(out)
                }
                "sort" => {
                    let mut v = l.clone();
                    // values that sort alike stand by their text: the same list in any order sorts the same
                    v.sort_by_cached_key(|x| (sort_key(self.ix, x), display(self.ix, x)));
                    Value::List(v)
                }
                "slice" => {
                    let (st, en) = slice_range(l.len(), n(0), n(1));
                    Value::List(l[st..en].to_vec())
                }
                "mean" | "average" => {
                    let v: Vec<f64> = l.iter().filter_map(|x| x.num()).collect();
                    if v.is_empty() {
                        Value::Null
                    } else {
                        Value::Num(v.iter().sum::<f64>() / v.len() as f64)
                    }
                }
                "sum" => Value::Num(l.iter().filter_map(|x| x.num()).sum()),
                "min" | "max" => {
                    let v: Vec<f64> = l.iter().filter_map(|x| x.num()).collect();
                    if v.is_empty() {
                        Value::Null
                    } else {
                        Value::Num(if m == "max" {
                            v.iter().cloned().fold(f64::MIN, f64::max)
                        } else {
                            v.iter().cloned().fold(f64::MAX, f64::min)
                        })
                    }
                }
                _ => return err(format!("lists have no {m}()")),
            },
            Value::Link(t, _) => match m {
                "linksTo" => Value::Bool(match (self.ix.resolve(t), a.first()) {
                    (Some(i), Some(v)) => self.file_of(v) == Some(i),
                    // a link to no file links to nothing, but to a link naming the same missing note
                    (None, Some(Value::Link(u, _))) => {
                        self.ix.resolve(u).is_none()
                            && !Index::target_key(t).is_empty()
                            && Index::target_key(u) == Index::target_key(t)
                    }
                    _ => false,
                }),
                "asFile" => self.ix.resolve(t).map(Value::File).unwrap_or(Value::Null),
                _ => match self.ix.resolve(t) {
                    Some(i) => return self.method(&Value::File(i), m, args),
                    None => Value::Null,
                },
            },
            Value::Null => Value::Null,
            _ => return err(format!("{}s have no {m}()", o.type_name())),
        })
    }
}

/// The longest text `repeat()` makes: a cell is for reading, and one formula runs for every file.
const MAX_TEXT: usize = 100_000;
/// The decimal places `toFixed()` takes, as in JavaScript.
const MAX_PLACES: f64 = 100.0;

fn slice_range(len: usize, a: Option<f64>, b: Option<f64>) -> (usize, usize) {
    let fix = |x: f64| {
        if x < 0.0 {
            (len as f64 + x).max(0.0) as usize
        } else {
            (x as usize).min(len)
        }
    };
    let st = a.map(fix).unwrap_or(0);
    let en = b.map(fix).unwrap_or(len).max(st);
    (st, en)
}

fn relative(d: &DateTime) -> String {
    crate::clock::read(crate::clock::Reads::Second);
    let now = now_local();
    let secs = (now.since(*d).ok().and_then(|s| {
        s.total((
            jiff::Unit::Second,
            jiff::SpanRelativeTo::days_are_24_hours(),
        ))
        .ok()
    }))
    .unwrap_or(0.0);
    let (a, future) = (secs.abs(), secs < 0.0);
    let (n, u) = if a < 60.0 {
        return "just now".into();
    } else if a < 3600.0 {
        (a / 60.0, "minute")
    } else if a < 86400.0 {
        (a / 3600.0, "hour")
    } else if a < 86400.0 * 30.0 {
        (a / 86400.0, "day")
    } else if a < 86400.0 * 365.0 {
        (a / 86400.0 / 30.0, "month")
    } else {
        (a / 86400.0 / 365.0, "year")
    };
    let n = n.round() as i64;
    let u = if n == 1 {
        u.to_string()
    } else {
        format!("{u}s")
    };
    if future {
        format!("in {n} {u}")
    } else {
        format!("{n} {u} ago")
    }
}

/// Plain text of a value.
pub fn display(ix: &Index, v: &Value) -> String {
    match v {
        Value::Null => String::new(),
        Value::Bool(b) => b.to_string(),
        Value::Num(n) => fmt_num(*n),
        Value::Str(s) => s.clone(),
        Value::Date(d, t) => fmt_date(d, *t),
        Value::Dur(s) => fmt_dur(s),
        Value::List(l) => l
            .iter()
            .map(|x| display(ix, x))
            .collect::<Vec<_>>()
            .join(", "),
        Value::Link(t, d) => d.clone().unwrap_or_else(|| {
            ix.resolve(t)
                .map(|i| ix.rows[i].basename.clone())
                .unwrap_or_else(|| t.clone())
        }),
        Value::File(i) => ix.rows[*i].basename.clone(),
        Value::Obj(o) => o
            .iter()
            .map(|(k, v)| format!("{k}: {}", display(ix, v)))
            .collect::<Vec<_>>()
            .join(", "),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ix() -> Index {
        let a = Row {
            path: "Books/Dune.md".into(),
            name: "Dune.md".into(),
            basename: "Dune".into(),
            folder: "Books".into(),
            ext: "md".into(),
            tags: vec!["#book/scifi".into()],
            links: vec!["Herbert".into()],
            props: vec![
                ("price".into(), Value::Num(12.5)),
                ("pages".into(), Value::Num(500.0)),
                ("status".into(), Value::Str("reading".into())),
                (
                    "released".into(),
                    Value::Date(parse_date("1965-08-01").unwrap().0, false),
                ),
            ],
            ..Default::default()
        };
        let b = Row {
            path: "Herbert.md".into(),
            name: "Herbert.md".into(),
            basename: "Herbert".into(),
            ext: "md".into(),
            ..Default::default()
        };
        Index::new(vec![a, b])
    }

    fn ev(src: &str) -> Value {
        let ix = ix();
        let formulas = vec![("ppu".to_string(), parse("(price / pages).toFixed(3)"))];
        let mut env = Env {
            ix: &ix,
            row: 0,
            this: Some(1),
            formulas: &formulas,
            vars: vec![],
            depth: 0,
        };
        let v = env.eval(&parse(src).unwrap()).unwrap();
        // keep the index alive for display()
        match v {
            Value::Link(..) | Value::File(_) => Value::Str(display(&ix, &v)),
            v => v,
        }
    }

    #[test]
    fn expressions() {
        assert!(ev("file.hasTag(\"book\")").truthy());
        assert!(!ev("file.hasTag(\"boo\")").truthy());
        assert!(ev("file.inFolder(\"Books\") && status != \"done\"").truthy());
        assert!(ev("file.hasLink(this)").truthy());
        assert!(matches!(ev("price * 2 + 1"), Value::Num(n) if n == 26.0));
        assert!(matches!(ev("formula.ppu"), Value::Str(s) if s == "0.025"));
        assert!(
            matches!(ev("if(price > 10, \"pricey\", \"cheap\")"), Value::Str(s) if s == "pricey")
        );
        assert!(matches!(ev("note.status.upper()"), Value::Str(s) if s == "READING"));
        assert!(
            matches!(ev("(released + \"1M\").format(\"YYYY-MM-DD\")"), Value::Str(s) if s == "1965-09-01")
        );
        assert!(ev("released < date(\"1970-01-01\")").truthy());
        assert!(
            matches!(ev("[1, 2, 3].map(value * 2).join(\",\")"), Value::Str(s) if s == "2,4,6")
        );
        assert!(matches!(ev("[3, 1, 2].filter(value > 1).length"), Value::Num(n) if n == 2.0));
        assert!(matches!(ev("file.name"), Value::Str(s) if s == "Dune.md"));
        assert!(parse_duration("1 week 2d").is_some());
        assert!(parse("price >").is_err());
    }

    fn show(src: &str) -> String {
        let ix = ix();
        let mut env = Env {
            ix: &ix,
            row: 0,
            this: Some(1),
            formulas: &[],
            vars: vec![],
            depth: 0,
        };
        display(&ix, &env.eval(&parse(src).unwrap()).unwrap())
    }

    #[test]
    fn a_fraction_of_a_duration_is_kept_or_refused() {
        assert!(parse_duration("1h -0.5h").is_none());
        assert!(parse_duration("1.5h -2h").is_none());
        let d = |t: &str| parse_duration(t).map(|s| fmt_dur(&s));
        for (src, want) in [
            ("1.5 hours", "1 hour 30 minutes"),
            ("1.5h", "1 hour 30 minutes"),
            (".5h", "30 minutes"),
            ("0.5d", "12 hours"),
            ("1.5w", "1 week 3 days 12 hours"),
            ("1.25m", "1 minute 15 seconds"),
            ("0.5y", "6 months"),
            ("1.25 years", "1 year 3 months"),
            ("-1.5h", "-1 hour -30 minutes"),
            ("1.5h 0.25h", "1 hour 45 minutes"),
            ("1.h 0.50m", "1 hour 30 seconds"),
            // as before
            ("2.0 days", "2 days"),
            ("1M", "1 month"),
            ("2 days", "2 days"),
            ("-3h", "-3 hours"),
            ("1 week 2d", "1 week 2 days"),
            ("1h, 30m", "1 hour 30 minutes"),
            ("0s", "0 seconds"),
        ] {
            assert_eq!(d(src).as_deref(), Some(want), "{src}");
        }
        // what is no whole number of months or seconds, no number, or out of range
        for src in [
            "1.5M",
            "0.1y",
            "0.5s",
            "0.001m",
            "0.0001h",
            "1.2.3h",
            ".h",
            "h",
            "1.5",
            "1.",
            "1.5 fortnights",
            "0.000000000000000001w 1d",
            "99999999999999999999h",
            "9223372036854775807h 1h",
            "9223372036854775807y",
            "0.1234567890123456789d",
            "5000000000d 0.5d",
        ] {
            assert_eq!(d(src), None, "{src}");
        }
        // in formulas and on dates
        assert_eq!(show("duration(\"1.5 hours\")"), "1 hour 30 minutes");
        assert!(matches!(ev("duration(\"1.5M\")"), Value::Null));
        assert_eq!(
            show("(date(\"2025-01-01\") + \"1.5h\").format(\"YYYY-MM-DD HH:mm\")"),
            "2025-01-01 01:30"
        );
        assert_eq!(
            show("date(\"2025-01-01\") + duration(\"1.5 hours\")"),
            "2025-01-01 01:30"
        );
        assert_eq!(
            show("date(\"2025-01-01 12:00\") - duration(\"0.5d\")"),
            "2025-01-01 00:00"
        );
        assert_eq!(show("date(\"2025-01-31\") + \"0.5y\""), "2025-07-31");
        assert_eq!(show("date(\"2025-01-01\") + \"1.5w\""), "2025-01-11 12:00");
        assert!(ev("date(\"2025-01-01\") + \"1.5h\" == date(\"2025-01-01 01:30\")").truthy());
        assert!(
            ev("duration(\"1.5h\") > duration(\"1h\") && duration(\"1.5h\") < duration(\"2h\")")
                .truthy()
        );
        assert!(
            ev(
                "duration(\"1.5h\") >= duration(\"90m\") && duration(\"1.5h\") <= duration(\"90m\")"
            )
            .truthy()
        );
    }

    /// Audit 14. A sign after the first one was dropped ("--2h" was 2 hours) and a part with
    /// a sign of its own turned the whole duration ("1h -30m" was 90 minutes back).
    #[test]
    fn a_duration_has_one_sign() {
        let d = |t: &str| parse_duration(t).map(|s| fmt_dur(&s));
        for (src, want) in [
            ("-2h", "-2 hours"),
            ("+2h", "2 hours"),
            ("- 2h", "-2 hours"),
            ("-1h 30m", "-1 hour -30 minutes"),
            ("-1h -30m", "-1 hour -30 minutes"),
            ("-1h, -30m", "-1 hour -30 minutes"),
            ("1h +30m", "1 hour 30 minutes"),
            ("+1h 30m", "1 hour 30 minutes"),
            ("-1.5h 15m", "-1 hour -45 minutes"),
            ("-1w 2d", "-1 week -2 days"),
        ] {
            assert_eq!(d(src).as_deref(), Some(want), "{src}");
        }
        for src in [
            "--2h", "++2h", "+-2h", "-+2h", "- -2h", "1h -30m", "-1h +30m", "+1h -30m", "1h --30m",
            "1h -0.5h", "-", "+", "2h -", "-h",
        ] {
            assert_eq!(d(src), None, "{src}");
        }
        let minutes = |t: &str| {
            parse_duration(t)
                .unwrap()
                .total((
                    jiff::Unit::Minute,
                    jiff::SpanRelativeTo::days_are_24_hours(),
                ))
                .unwrap()
        };
        assert_eq!(
            (minutes("-1h 30m"), minutes("-1h -30m"), minutes("1h +30m")),
            (-90.0, -90.0, 90.0)
        );
        // in formulas: what is no duration is no value, and moves no date
        assert_eq!(
            show("date(\"2025-01-01 12:00\") + \"-1h 30m\""),
            "2025-01-01 10:30"
        );
        assert_eq!(
            show("date(\"2025-01-01 12:00\") - duration(\"-1h 30m\")"),
            "2025-01-01 13:30"
        );
        assert!(matches!(ev("duration(\"--2h\")"), Value::Null));
        assert!(matches!(ev("duration(\"1h -30m\")"), Value::Null));
    }

    /// Audit 14. A date was its first ten characters and the eight after them: what followed
    /// ("12:34:56 draft", a fraction of a second, an offset) was dropped without a word.
    #[test]
    fn a_date_is_the_whole_text() {
        let d = |t: &str| parse_date(t).map(|(d, time)| (d.to_string(), time));
        for (src, want, time) in [
            ("2026-11-28", "2026-11-28T00:00:00", false),
            (" 2026-11-28 ", "2026-11-28T00:00:00", false),
            ("2026-11-28 12:34", "2026-11-28T12:34:00", true),
            ("2026-11-28T12:34", "2026-11-28T12:34:00", true),
            ("2026-11-28  12:34:56", "2026-11-28T12:34:56", true),
            ("2026-11-28T12:34:56", "2026-11-28T12:34:56", true),
            ("2026-11-28T12:34:56Z", "2026-11-28T12:34:56", true),
            ("2026-11-28T12:34Z", "2026-11-28T12:34:00", true),
            ("2026-11-28 00:00", "2026-11-28T00:00:00", true),
            // the fraction of the second is kept, not cut off
            ("2026-11-28 12:34:56.789", "2026-11-28T12:34:56.789", true),
            ("2026-11-28T12:34:56.789Z", "2026-11-28T12:34:56.789", true),
        ] {
            assert_eq!(d(src), Some((want.to_string(), time)), "{src}");
        }
        for src in [
            "2026-11-28 12:34:56 draft",
            "2026-11-28 12:34:56draft",
            "2026-11-28 draft",
            "2026-11-28draft",
            "2026-11-28 12:34:56+02:00",
            "2026-11-28T12:34:56-0200",
            "2026-11-28T12:34+02",
            "2026-11-28T12:34:56ZZ",
            "2026-11-28T12:34:56 Z",
            "2026-11-28T",
            "2026-11-28TT12:34",
            "2026-11-28T 12:34",
            "2026-11-28 T12:34",
            "2026-11-28 Z",
            "2026-11-28 25:00",
            "2026-11-28 12:60",
            "2026-11-28 12:34:61",
            "2026-11-28 12:34:56.",
            "2026-11-28 :34",
            "2026-11-28 12:34:56:78",
            "2026-11-28 12.5",
            "2026-13-01",
            "2026-02-30",
            "2026-11-2",
            "2026-11-28é",
            "é2026-11-28",
            "",
        ] {
            assert_eq!(d(src), None, "{src}");
        }
        assert_eq!(show("date(\"2026-11-28 12:34:56.789\").millisecond"), "789");
        assert!(matches!(
            ev("date(\"2026-11-28 12:34:56 draft\")"),
            Value::Null
        ));
        // text that only starts like a date stays text: no date method reads it as one
        assert_eq!(
            fails("\"2026-11-28 12:34:56 draft\".format(\"YYYY\")"),
            "text has no format()"
        );
        assert_eq!(
            show("\"2026-11-28 12:34:56\".format(\"YYYY HH:mm:ss\")"),
            "2026 12:34:56"
        );
    }

    fn fails(src: &str) -> String {
        let ix = ix();
        let mut env = Env {
            ix: &ix,
            row: 0,
            this: Some(1),
            formulas: &[],
            vars: vec![],
            depth: 0,
        };
        env.eval(&parse(src).unwrap())
            .map(|v| display(&ix, &v))
            .expect_err(src)
    }

    /// Audit 17. `repeat()` and `toFixed()` took any count: a text of any length for every
    /// file of the vault, a panic on a count without end.
    #[test]
    fn repeat_and_the_decimal_places_are_bounded() {
        assert_eq!(show("\"ab\".repeat(3)"), "ababab");
        assert_eq!(show("\"ab\".repeat(2.9)"), "abab");
        for none in ["0", "-1", "0 / 0", "\"x\"", ""] {
            assert_eq!(show(&format!("\"ab\".repeat({none})")), "", "{none}");
        }
        assert_eq!(show("\"\".repeat(1 / 0)"), "");
        // the bound is on what is made, in bytes: up to it and not past it
        assert_eq!(show("\"ab\".repeat(50000).length"), "100000");
        assert_eq!(show("\"é\".repeat(50000).length"), "50000");
        let big = format!("1{}", "0".repeat(300)); // the lexer has no 1e300
        let long = "repeat() would make a text of more than 100000 bytes";
        for src in [
            "\"ab\".repeat(50001)",
            "\"é\".repeat(50001)",
            "\"a\".repeat(100001)",
            &format!("\"a\".repeat({big})"),
            "\"a\".repeat(1 / 0)",
            "\"ab\".repeat(50000).repeat(2)",
            "\"a\".repeat(18446744073709551615)",
            "\"ab\".repeat(9223372036854775808)",
        ] {
            assert_eq!(fails(src), long, "{src}");
        }
        for (src, want) in [
            ("(2 / 3).toFixed(3)", "0.667"),
            ("(2 / 3).toFixed()", "1"),
            ("(2 / 3).toFixed(0)", "1"),
            ("(2 / 3).toFixed(2.9)", "0.67"),
            ("(2 / 3).toFixed(-0.5)", "1"),
            ("1.toFixed(1)", "1.0"),
        ] {
            assert_eq!(show(src), want, "{src}");
        }
        assert_eq!(show("(1 / 4).toFixed(100).length"), "102");
        for src in [
            "1.5.toFixed(101)",
            "1.5.toFixed(-1)",
            &format!("1.5.toFixed({big})"),
            "1.5.toFixed(1 / 0)",
            "1.5.toFixed(0 / 0)",
            "1.5.toFixed(-1 / 0)",
        ] {
            assert_eq!(
                fails(src),
                "toFixed() takes 0 to 100 decimal places",
                "{src}"
            );
        }
        // round(): places a number does not have change nothing, where NaN came out before
        for (src, want) in [
            ("1.2345.round(2)", "1.23"),
            ("1234.5.round(-2)", "1200"),
            ("1.5.round()", "2"),
            ("1.2345.round(400)", "1.2345"),
            ("1.2345.round(100000000000)", "1.2345"),
            ("1234.5.round(-400)", "0"),
            ("1234.5.round(-100000000000)", "0"),
            (&format!("({big} * 10).round(10) == {big} * 10"), "true"),
            ("0.round(400)", "0"),
        ] {
            assert_eq!(show(src), want, "{src}");
        }
    }

    #[test]
    fn links_to_needs_a_file_or_the_same_missing_note() {
        for src in [
            "link(\"Herbert\").linksTo(file(\"Herbert\"))",
            "link(\"Herbert\").linksTo(link(\"herbert|H\"))",
            "link(\"[[Herbert#Life]]\").linksTo(\"Herbert.md\")",
            "link(\"Dune\").linksTo(file)",
            "link(\"Herbert\").linksTo(this)",
            // neither is a note: the same name is the same missing note
            "link(\"Nope\").linksTo(link(\"nope#part\", \"shown\"))",
        ] {
            assert!(ev(src).truthy(), "{src}");
        }
        for src in [
            // two targets that are no notes used to be one
            "link(\"Nope\").linksTo(link(\"Other\"))",
            "link(\"Nope\").linksTo(\"Other\")",
            "link(\"Nope\").linksTo(\"Nope\")",
            "link(\"Nope\").linksTo()",
            "link(\"Nope\").linksTo(null)",
            "link(\"Nope\").linksTo(note.missing)",
            "link(\"Nope\").linksTo(5)",
            "link(\"Nope\").linksTo(true)",
            "link(\"Nope\").linksTo([link(\"Nope\")])",
            "link(\"Nope\").linksTo(file)",
            "link(\"Nope\").linksTo(link(\"Herbert\"))",
            "link(\"Herbert\").linksTo(link(\"Nope\"))",
            "link(\"Herbert\").linksTo(link(\"Dune\"))",
            "link(\"Herbert\").linksTo()",
            "link(\"Herbert\").linksTo(null)",
            "link(\"Herbert\").linksTo(1)",
            "link(\"\").linksTo(link(\"\"))",
            "link(\"#top\").linksTo(link(\"|alias\"))",
        ] {
            assert!(matches!(ev(src), Value::Bool(false)), "{src}");
        }
    }

    #[test]
    fn sorting_is_one_order_over_all_values() {
        let ix = ix();
        let s = |t: &str| Value::Str(t.into());
        let date = |t: &str, time: bool| Value::Date(parse_date(t).unwrap().0, time);
        let dur = |t: &str| Value::Dur(parse_duration(t).unwrap());
        let vals = vec![
            Value::Null,
            s(""),
            Value::List(vec![]),
            Value::Bool(true),
            Value::Bool(false),
            Value::Num(2.0),
            Value::Num(-0.0),
            Value::Num(0.0),
            Value::Num(f64::NAN),
            Value::Num(f64::INFINITY),
            Value::Num(f64::NEG_INFINITY),
            Value::Num(1e300),
            s("2"),
            s("10"),
            s("11a"),
            s("1a"),
            s(" 2 "),
            s("2.0"),
            s("-3"),
            s("-3x"),
            s("1.5"),
            s("1.25"),
            s("1.7a"),
            s("1e3"),
            s("1e999"),
            s("inf"),
            s("NaN"),
            s("-"),
            s("+"),
            s("1."),
            s(".5"),
            s("٣"),
            s("abc"),
            s("ABC"),
            s("Abd"),
            s("é"),
            s("2025-01-01"),
            s("2025-01-01 meeting"),
            date("2025-01-01", false),
            date("2024-12-31 23:59", true),
            dur("1.5h"),
            dur("90m"),
            dur("1M"),
            dur("29d"),
            dur("-1y"),
            Value::Link("Herbert".into(), None),
            Value::Link("Nope".into(), Some("10".into())),
            Value::File(0),
            Value::List(vec![Value::Num(1.0), s("b")]),
            Value::Obj(vec![("k".into(), Value::Num(1.0))]),
        ];
        let keys: Vec<SortKey> = vals.iter().map(|v| sort_key(&ix, v)).collect();
        use std::cmp::Ordering::*;
        for (i, a) in keys.iter().enumerate() {
            assert_eq!(a.cmp(a), Equal, "{:?}", vals[i]);
            for (j, b) in keys.iter().enumerate() {
                assert_eq!(
                    a.cmp(b),
                    b.cmp(a).reverse(),
                    "{:?} and {:?}",
                    vals[i],
                    vals[j]
                );
                // what is empty is last
                assert_eq!(
                    vals[i].is_empty() && !vals[j].is_empty(),
                    a.cmp(b) == Greater && *a == SortKey::Empty,
                    "{:?} and {:?}",
                    vals[i],
                    vals[j]
                );
                for (k, c) in keys.iter().enumerate() {
                    if a.cmp(b) != Greater && b.cmp(c) != Greater {
                        assert_ne!(
                            a.cmp(c),
                            Greater,
                            "{:?} <= {:?} <= {:?}",
                            vals[i],
                            vals[j],
                            vals[k]
                        );
                    }
                }
            }
        }
        let order =
            |t: &[&str]| -> Vec<SortKey> { t.iter().map(|x| sort_key(&ix, &s(x))).collect() };
        for seq in [
            &[
                "-3",
                "-3x",
                ".5",
                "1a",
                "1e999",
                "1.25",
                "1.5",
                "1.7a",
                "2",
                "10",
                "11a",
                "1e3",
                "2025-01-01 meeting",
                "2025-01-01",
                "+",
                "-",
                "abc",
                "inf",
            ][..],
            &["2", "2.0", " 2 "],
            &["abc", "ABC"],
        ] {
            let k = order(seq);
            let strict = seq.len() > 3;
            assert!(
                k.windows(2)
                    .all(|w| if strict { w[0] < w[1] } else { w[0] == w[1] }),
                "{seq:?}"
            );
        }
        assert_eq!(sort_key(&ix, &Value::Num(2.0)), sort_key(&ix, &s("2")));
        assert_eq!(
            sort_key(&ix, &Value::Num(-0.0)),
            sort_key(&ix, &Value::Num(0.0))
        );
        assert_eq!(sort_key(&ix, &dur("1.5h")), sort_key(&ix, &dur("90m")));
        assert!(sort_key(&ix, &dur("29d")) < sort_key(&ix, &dur("1M")));
        assert_eq!(
            sort_key(&ix, &date("2025-01-01", false)),
            sort_key(&ix, &s("2025-01-01"))
        );
    }

    #[test]
    fn a_list_sorts_the_same_from_any_order() {
        let items = [
            "\"11a\"",
            "2",
            "\"10\"",
            "\"1a\"",
            "null",
            "\"b\"",
            "\"B\"",
            "date(\"2024-01-01\")",
            "duration(\"1.5h\")",
            "true",
        ];
        let want = "1a|2|10|11a|2024-01-01|1 hour 30 minutes|B|b|true|";
        // every rotation of the list, forwards and backwards, and each pair swapped
        let mut orders: Vec<Vec<&str>> = vec![];
        for turn in 0..items.len() {
            let mut v = items.to_vec();
            v.rotate_left(turn);
            orders.push(v.clone());
            v.reverse();
            orders.push(v);
            for other in turn + 1..items.len() {
                let mut v = items.to_vec();
                v.swap(turn, other);
                orders.push(v);
            }
        }
        for o in orders {
            assert_eq!(
                show(&format!("[{}].sort().join(\"|\")", o.join(", "))),
                want,
                "{o:?}"
            );
        }
        assert_eq!(
            show("[\"11a\", \"2\", \"10\"].sort().join(\",\")"),
            "2,10,11a"
        );
        assert_eq!(
            show("[\"10\", \"11a\", \"2\"].sort().reverse().join(\",\")"),
            "11a,10,2"
        );
        assert_eq!(show("[3, 1, 2].sort().join(\",\")"), "1,2,3");
        // `<` and `>` are as they were: by number where both are numbers, else by text, and nothing between unlike values
        assert!(ev("\"2\" < \"10\" && \"10\" < \"11a\" && \"11a\" < \"2\"").truthy());
        assert!(!ev("\"a\" < 1 || \"a\" > 1 || true < \"x\"").truthy());
        assert!(ev("2 < \"10\" && \"b\" > \"A\"").truthy());
    }
}
