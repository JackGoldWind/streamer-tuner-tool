//! Lee la ficha de un programa .NET (ECMA-335) como datos, sin ejecutarlo: sus clases, propiedades,
//! atributos y valores de fábrica. Todo lo que no cuadre da `None`.

use std::ops::Range;

pub(crate) const TYPE_REF: usize = 0x01;
pub(crate) const TYPE_DEF: usize = 0x02;
pub(crate) const FIELD: usize = 0x04;
pub(crate) const METHOD: usize = 0x06;
const INTERFACE: usize = 0x09;
const MEMBER_REF: usize = 0x0a;
const CONSTANT: usize = 0x0b;
const ATTRIBUTE: usize = 0x0c;
const PROPERTY_MAP: usize = 0x15;
pub(crate) const PROPERTY: usize = 0x17;
const SEMANTICS: usize = 0x18;
const TYPE_SPEC: usize = 0x1b;

/// Una fila: tabla y número, que empieza en 1.
pub(crate) type Token = (usize, usize);

enum Col {
    N(usize),
    Str,
    Guid,
    Blob,
    Row(usize),
    /// Varias tablas posibles: bits de la marca y tablas.
    Any(u32, &'static [usize]),
}
use Col::*;

const NONE: usize = 0x3f;
const TYPE: Col = Any(2, &[TYPE_DEF, TYPE_REF, TYPE_SPEC]);
const OWNER: Col = Any(5, &[6, 4, 1, 2, 8, 9, 0x0a, 0, 0x0e, 0x17, 0x14, 0x11, 0x1a, 0x1b, 0x20, 0x23, 0x26, 0x27, 0x28, 0x2a, 0x2c, 0x2b]);
const ANY_METHOD: Col = Any(1, &[6, 0x0a]);
const PLACE: Col = Any(2, &[0x26, 0x23, 0x27]);

fn columns(table: usize) -> Option<&'static [Col]> {
    Some(match table {
        0x00 => &[N(2), Str, Guid, Guid, Guid],
        0x01 => &[Any(2, &[0, 0x1a, 0x23, 1]), Str, Str],
        0x02 => &[N(4), Str, Str, TYPE, Row(4), Row(6)],
        0x03 => &[Row(4)],
        0x04 => &[N(2), Str, Blob],
        0x05 => &[Row(6)],
        0x06 => &[N(4), N(2), N(2), Str, Blob, Row(8)],
        0x07 => &[Row(8)],
        0x08 => &[N(2), N(2), Str],
        0x09 => &[Row(2), TYPE],
        0x0a => &[Any(3, &[2, 1, 0x1a, 6, 0x1b]), Str, Blob],
        0x0b => &[N(2), Any(2, &[4, 8, 0x17]), Blob],
        0x0c => &[OWNER, Any(3, &[NONE, NONE, 6, 0x0a, NONE]), Blob],
        0x0d => &[Any(1, &[4, 8]), Blob],
        0x0e => &[N(2), Any(2, &[2, 6, 0x20]), Blob],
        0x0f => &[N(2), N(4), Row(2)],
        0x10 => &[N(4), Row(4)],
        0x11 | 0x1b => &[Blob],
        0x12 => &[Row(2), Row(0x14)],
        0x13 => &[Row(0x14)],
        0x14 => &[N(2), Str, TYPE],
        0x15 => &[Row(2), Row(0x17)],
        0x16 => &[Row(0x17)],
        0x17 => &[N(2), Str, Blob],
        0x18 => &[N(2), Row(6), Any(1, &[0x14, 0x17])],
        0x19 => &[Row(2), ANY_METHOD, ANY_METHOD],
        0x1a => &[Str],
        0x1c => &[N(2), Any(1, &[4, 6]), Str, Row(0x1a)],
        0x1d => &[N(4), Row(4)],
        0x1e => &[N(4), N(4)],
        0x1f | 0x21 => &[N(4)],
        0x20 => &[N(4), N(2), N(2), N(2), N(2), N(4), Blob, Str, Str],
        0x22 => &[N(4), N(4), N(4)],
        0x23 => &[N(2), N(2), N(2), N(2), N(4), Blob, Str, Str, Blob],
        0x24 => &[N(4), Row(0x23)],
        0x25 => &[N(4), N(4), N(4), Row(0x23)],
        0x26 => &[N(4), Str, Blob],
        0x27 => &[N(4), N(4), Str, Str, PLACE],
        0x28 => &[N(4), N(4), Str, PLACE],
        0x29 => &[Row(2), Row(2)],
        0x2a => &[N(2), N(2), Any(1, &[2, 6]), Str],
        0x2b => &[ANY_METHOD, Blob],
        0x2c => &[Row(0x2a), TYPE],
        _ => return None,
    })
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Val {
    Bool(bool),
    Int(i64),
    Num(f64),
    Text(String),
    Null,
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Kind {
    Bool,
    /// Menor y mayor.
    Int(i64, i64),
    F32,
    F64,
    Text,
    Type(Token),
    Other,
}

pub(crate) struct Attribute {
    pub(crate) name: String,
    pub(crate) args: Vec<Val>,
    pub(crate) named: Vec<(String, Val)>,
}

struct Table {
    at: usize,
    rows: usize,
    row: usize,
    widths: Vec<usize>,
}

pub(crate) struct Assembly {
    b: Vec<u8>,
    /// Dirección, tamaño y lugar en el archivo.
    sections: Vec<(usize, usize, usize)>,
    strings: Range<usize>,
    user: Range<usize>,
    blobs: Range<usize>,
    tables: Vec<Option<Table>>,
}

fn num(b: &[u8], at: usize, size: usize) -> Option<usize> {
    Some(b.get(at..at.checked_add(size)?)?.iter().rev().fold(0, |n, x| n << 8 | *x as usize))
}

/// Un número comprimido y lo que ocupa.
fn packed(b: &[u8]) -> Option<(usize, usize)> {
    let f = *b.first()? as usize;
    Some(match f {
        0..=0x7f => (f, 1),
        0x80..=0xbf => ((f & 0x3f) << 8 | *b.get(1)? as usize, 2),
        0xc0..=0xdf => ((f & 0x1f) << 24 | (*b.get(1)? as usize) << 16 | (*b.get(2)? as usize) << 8 | *b.get(3)? as usize, 4),
        _ => return None,
    })
}

struct Cursor<'a>(&'a [u8]);

impl<'a> Cursor<'a> {
    fn take(&mut self, n: usize) -> Option<&'a [u8]> {
        let (a, b) = (self.0.get(..n)?, self.0.get(n..)?);
        self.0 = b;
        Some(a)
    }
    fn byte(&mut self) -> Option<u8> {
        self.take(1).map(|b| b[0])
    }
    fn packed(&mut self) -> Option<usize> {
        let (v, n) = packed(self.0)?;
        self.take(n)?;
        Some(v)
    }
    fn text(&mut self) -> Option<Val> {
        if self.0.first() == Some(&0xff) {
            self.byte()?;
            return Some(Val::Null);
        }
        let n = self.packed()?;
        Some(Val::Text(String::from_utf8_lossy(self.take(n)?).into_owned()))
    }
    fn value(&mut self, kind: u8) -> Option<Val> {
        let whole = |b: &[u8], signed: bool| {
            let n = b.iter().rev().fold(0u64, |n, x| n << 8 | *x as u64);
            let gap = 64 - 8 * b.len() as u32;
            Val::Int(if signed { (n << gap) as i64 >> gap } else { n as i64 })
        };
        Some(match kind {
            0x02 => Val::Bool(self.byte()? != 0),
            0x04 | 0x05 => whole(self.take(1)?, kind == 4),
            0x03 | 0x06 | 0x07 => whole(self.take(2)?, kind == 6),
            // Una lista cerrada se guarda como un entero.
            0x08 | 0x09 | 0x11 => whole(self.take(4)?, kind != 9),
            0x0a | 0x0b => whole(self.take(8)?, true),
            0x0c => Val::Num(f32::from_le_bytes(self.take(4)?.try_into().ok()?).to_string().parse().ok()?),
            0x0d => Val::Num(f64::from_le_bytes(self.take(8)?.try_into().ok()?)),
            0x0e | 0x12 | 0x50 => self.text()?,
            // Cualquier cosa: antes dice qué es.
            0x1c | 0x51 => {
                let k = self.byte()?;
                self.boxed(k)?
            }
            _ => return None,
        })
    }
    fn boxed(&mut self, kind: u8) -> Option<Val> {
        if kind == 0x55 {
            self.text()?;
            return self.value(0x08);
        }
        self.value(kind)
    }
}

impl Assembly {
    pub(crate) fn open(path: &std::path::Path) -> Option<Self> {
        path.metadata().ok().filter(|m| m.len() < 40_000_000)?;
        Self::new(std::fs::read(path).ok()?)
    }

    pub(crate) fn new(b: Vec<u8>) -> Option<Self> {
        let pe = num(&b, 0x3c, 4)?;
        if b.get(pe..pe + 4)? != b"PE\0\0" {
            return None;
        }
        let (count, optional) = (num(&b, pe + 6, 2)?, num(&b, pe + 20, 2)?);
        let start = pe + 24;
        let dirs = start + if num(&b, start, 2)? == 0x20b { 112 } else { 96 };
        let sections = (0..count)
            .map(|i| {
                let s = start + optional + i * 40;
                Some((num(&b, s + 12, 4)?, num(&b, s + 8, 4)?.max(num(&b, s + 16, 4)?), num(&b, s + 20, 4)?))
            })
            .collect::<Option<Vec<_>>>()?;
        let mut a = Self { b, sections, strings: 0..0, user: 0..0, blobs: 0..0, tables: vec![] };
        let cli = a.offset(num(&a.b, dirs + 14 * 8, 4).filter(|n| *n > 0)?)?;
        let root = a.offset(num(&a.b, cli + 8, 4)?)?;
        if num(&a.b, root, 4)? != 0x424a_5342 {
            return None;
        }
        let mut at = root + 16 + num(&a.b, root + 12, 4)?;
        let streams = num(&a.b, at + 2, 2)?;
        at += 4;
        let mut tables = None;
        for _ in 0..streams {
            let from = root + num(&a.b, at, 4)?;
            let range = from..from.checked_add(num(&a.b, at + 4, 4)?)?;
            a.b.get(range.clone())?;
            let name = a.b.get(at + 8..)?.iter().take(32).take_while(|c| **c != 0).copied().collect::<Vec<u8>>();
            match name.as_slice() {
                b"#Strings" => a.strings = range,
                b"#US" => a.user = range,
                b"#Blob" => a.blobs = range,
                b"#~" => tables = Some(from),
                _ => {}
            }
            at += 8 + (name.len() / 4 + 1) * 4;
        }
        a.layout(tables?)?;
        Some(a)
    }

    fn layout(&mut self, from: usize) -> Option<()> {
        let (heaps, valid) = (num(&self.b, from + 6, 1)?, num(&self.b, from + 8, 8)?);
        let mut at = from + 24;
        let mut rows = [0usize; 64];
        for (t, n) in rows.iter_mut().enumerate() {
            if valid >> t & 1 == 1 {
                *n = num(&self.b, at, 4)?;
                at += 4;
            }
        }
        let wide = |big: bool| if big { 4 } else { 2 };
        for (t, n) in rows.iter().enumerate() {
            if *n == 0 {
                self.tables.push(None);
                continue;
            }
            let widths: Vec<usize> = columns(t)?
                .iter()
                .map(|c| match c {
                    N(n) => *n,
                    Str => wide(heaps & 1 != 0),
                    Guid => wide(heaps & 2 != 0),
                    Blob => wide(heaps & 4 != 0),
                    Row(t) => wide(rows[*t] > 0xffff),
                    Any(bits, l) => wide(l.iter().any(|t| rows[*t] >= 1 << (16 - bits))),
                })
                .collect();
            let row: usize = widths.iter().sum();
            self.b.get(at..at.checked_add(row.checked_mul(*n)?)?)?;
            self.tables.push(Some(Table { at, rows: *n, row, widths }));
            at += row * n;
        }
        Some(())
    }

    fn offset(&self, rva: usize) -> Option<usize> {
        self.sections.iter().find(|(v, size, _)| (*v..v + size).contains(&rva)).map(|(v, _, raw)| rva - v + raw)
    }

    pub(crate) fn rows(&self, table: usize) -> usize {
        self.tables.get(table).and_then(Option::as_ref).map_or(0, |t| t.rows)
    }

    fn cell(&self, (table, row): Token, col: usize) -> Option<usize> {
        let t = self.tables.get(table)?.as_ref()?;
        (1..=t.rows).contains(&row).then_some(())?;
        num(&self.b, t.at + (row - 1) * t.row + t.widths[..col].iter().sum::<usize>(), t.widths[col])
    }

    fn text(&self, at: Token, col: usize) -> Option<String> {
        let from = self.strings.start + self.cell(at, col)?;
        let b = self.b.get(from..self.strings.end)?;
        Some(String::from_utf8_lossy(&b[..b.iter().position(|c| *c == 0)?]).into_owned())
    }

    fn blob(&self, at: Token, col: usize) -> Option<&[u8]> {
        let b = self.b.get(self.blobs.start + self.cell(at, col)?..self.blobs.end)?;
        let (n, used) = packed(b)?;
        b.get(used..used + n)
    }

    fn any(&self, at: Token, col: usize) -> Option<Token> {
        let Any(bits, l) = columns(at.0)?.get(col)? else { return None };
        decode(self.cell(at, col)?, *bits, l)
    }

    /// Las filas que cuelgan de otra: de la suya a la de la siguiente.
    fn children(&self, at: Token, col: usize, table: usize) -> Range<usize> {
        let from = self.cell(at, col).unwrap_or(0);
        let to = self.cell((at.0, at.1 + 1), col).unwrap_or(self.rows(table) + 1);
        if from == 0 { 0..0 } else { from..to.min(self.rows(table) + 1) }
    }

    pub(crate) fn name(&self, at: Token) -> Option<String> {
        self.text(at, match at.0 {
            TYPE_REF | TYPE_DEF | FIELD | MEMBER_REF | PROPERTY => 1,
            METHOD => 3,
            _ => return None,
        })
    }

    pub(crate) fn types(&self) -> impl Iterator<Item = Token> {
        (1..=self.rows(TYPE_DEF)).map(|i| (TYPE_DEF, i))
    }

    pub(crate) fn base(&self, class: Token) -> Option<Token> {
        self.any(class, 3).filter(|t| t.1 > 0)
    }

    /// De `Base<X>`: el nombre de `Base` y X.
    pub(crate) fn generic(&self, spec: Token) -> Option<(String, Token)> {
        if spec.0 != TYPE_SPEC {
            return None;
        }
        let mut c = Cursor(self.blob(spec, 0)?);
        if c.byte()? != 0x15 {
            return None;
        }
        c.byte()?;
        let of = self.token(&mut c)?;
        (c.packed()? == 1).then_some(())?;
        c.byte()?;
        Some((self.name(of)?, self.token(&mut c)?))
    }

    fn token(&self, c: &mut Cursor) -> Option<Token> {
        decode(c.packed()?, 2, &[TYPE_DEF, TYPE_REF, TYPE_SPEC])
    }

    pub(crate) fn implements(&self, name: &str) -> bool {
        (1..=self.rows(INTERFACE)).any(|i| self.any((INTERFACE, i), 1).and_then(|t| self.name(t)).is_some_and(|n| n == name))
    }

    pub(crate) fn properties(&self, class: Token) -> Vec<Token> {
        let map = (1..=self.rows(PROPERTY_MAP)).find(|i| self.cell((PROPERTY_MAP, *i), 0) == Some(class.1));
        map.map_or(0..0, |i| self.children((PROPERTY_MAP, i), 1, PROPERTY)).map(|i| (PROPERTY, i)).collect()
    }

    /// Se puede escribir desde fuera.
    pub(crate) fn settable(&self, property: Token) -> bool {
        (1..=self.rows(SEMANTICS)).any(|i| {
            let at = (SEMANTICS, i);
            self.cell(at, 0) == Some(1) && self.any(at, 2) == Some(property) && self.cell(at, 1).and_then(|m| self.cell((METHOD, m), 2)).is_some_and(|f| f & 7 == 6 && f & 0x10 == 0)
        })
    }

    pub(crate) fn kind(&self, property: Token) -> Option<Kind> {
        let mut c = Cursor(self.blob(property, 2)?);
        c.byte()?;
        if c.packed()? != 0 {
            return None;
        }
        // Las marcas del compilador («init») van delante del tipo.
        let mut k = c.byte()?;
        while k == 0x1f || k == 0x20 {
            self.token(&mut c)?;
            k = c.byte()?;
        }
        Some(match k {
            0x02 => Kind::Bool,
            0x04 => Kind::Int(i8::MIN as i64, i8::MAX as i64),
            0x05 => Kind::Int(0, u8::MAX as i64),
            0x06 => Kind::Int(i16::MIN as i64, i16::MAX as i64),
            0x07 => Kind::Int(0, u16::MAX as i64),
            0x08 => Kind::Int(i32::MIN as i64, i32::MAX as i64),
            0x09 => Kind::Int(0, u32::MAX as i64),
            // Más allá, la pantalla no cuenta bien.
            0x0a => Kind::Int(-(1 << 53), 1 << 53),
            0x0b => Kind::Int(0, 1 << 53),
            0x0c => Kind::F32,
            0x0d => Kind::F64,
            0x0e => Kind::Text,
            0x11 | 0x12 => Kind::Type(self.token(&mut c)?),
            _ => Kind::Other,
        })
    }

    /// Nombre y valor de cada opción, si es una lista cerrada.
    pub(crate) fn members(&self, class: Token) -> Option<Vec<(Token, String, i64)>> {
        if class.0 != TYPE_DEF || self.name(self.base(class)?)? != "Enum" {
            return None;
        }
        let constant = |f: usize| {
            let at = (1..=self.rows(CONSTANT)).map(|i| (CONSTANT, i)).find(|c| self.any(*c, 1) == Some((FIELD, f)))?;
            match Cursor(self.blob(at, 2)?).value(self.cell(at, 0)? as u8)? {
                Val::Int(n) => Some(n),
                _ => None,
            }
        };
        Some(self.children(class, 4, FIELD).filter_map(|f| Some(((FIELD, f), self.name((FIELD, f))?, constant(f)?))).collect())
    }

    pub(crate) fn attributes(&self, owner: Token) -> Vec<Attribute> {
        (1..=self.rows(ATTRIBUTE)).map(|i| (ATTRIBUTE, i)).filter(|a| self.any(*a, 0) == Some(owner)).filter_map(|a| self.attribute(a)).collect()
    }

    fn attribute(&self, at: Token) -> Option<Attribute> {
        let maker = self.any(at, 1)?;
        let (class, sign) = match maker.0 {
            MEMBER_REF => (self.any(maker, 0)?, self.blob(maker, 2)?),
            _ => (self.types().find(|t| self.children(*t, 5, METHOD).contains(&maker.1))?, self.blob(maker, 4)?),
        };
        let mut out = Attribute { name: self.name(class)?, args: vec![], named: vec![] };
        let mut c = Cursor(self.blob(at, 2)?);
        // Lo que no se sepa leer deja el atributo a medias, pero con su nombre.
        let _ = self.arguments(&mut out, &mut c, sign);
        Some(out)
    }

    fn arguments(&self, out: &mut Attribute, c: &mut Cursor, sign: &[u8]) -> Option<()> {
        let mut s = Cursor(sign);
        s.byte()?;
        let n = s.packed()?;
        s.byte()?;
        c.take(2)?;
        for _ in 0..n {
            let k = s.byte()?;
            if k == 0x11 || k == 0x12 {
                self.token(&mut s)?;
            }
            out.args.push(c.value(k)?);
        }
        for _ in 0..num(c.take(2)?, 0, 2)? {
            c.byte()?;
            let k = c.byte()?;
            if k == 0x55 {
                c.text()?;
            }
            let Val::Text(name) = c.text()? else { return None };
            let v = c.value(if k == 0x55 { 0x08 } else { k })?;
            out.named.push((name, v));
        }
        Some(())
    }

    pub(crate) fn methods(&self, class: Token) -> Vec<Token> {
        self.children(class, 5, METHOD).map(|i| (METHOD, i)).collect()
    }

    fn code(&self, method: Token) -> Option<&[u8]> {
        let at = self.offset(self.cell(method, 0).filter(|n| *n > 0)?)?;
        let first = num(&self.b, at, 1)?;
        let (from, size) = if first & 3 == 2 { (at + 1, first >> 2) } else { (at + 12, num(&self.b, at + 4, 4)?) };
        self.b.get(from..from.checked_add(size)?)
    }

    fn literal(&self, at: usize) -> Option<String> {
        let b = self.b.get(self.user.start + at..self.user.end)?;
        let (n, used) = packed(b)?;
        Some(String::from_utf16_lossy(&b.get(used..used + n)?.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect::<Vec<_>>()))
    }

    /// Lo que un constructor pone en cada propiedad. `None`: lo calcula.
    pub(crate) fn starts(&self, class: Token) -> Vec<(String, Option<Val>)> {
        let mut out = vec![];
        for m in self.methods(class).into_iter().filter(|m| self.name(*m).is_some_and(|n| n == ".ctor")) {
            let Some(code) = self.code(m) else { continue };
            // stfld del campo que guarda la propiedad.
            for i in 0..code.len().saturating_sub(4) {
                if code[i] != 0x7d || code[i + 4] as usize != FIELD {
                    continue;
                }
                let Some(name) = num(code, i + 1, 3).and_then(|f| self.name((FIELD, f))) else { continue };
                if let Some(p) = name.strip_prefix('<').and_then(|n| n.strip_suffix(">k__BackingField")) {
                    out.push((p.to_string(), self.constant_before(&code[..i]).or_else(|| {
                        // Un entero pequeño que pasa a largo.
                        self.constant_before(code[..i].strip_suffix(&[0x6a])?)
                    })));
                }
            }
        }
        out
    }

    /// `ldarg.0` y una constante, justo al final.
    fn constant_before(&self, code: &[u8]) -> Option<Val> {
        let tail = |n: usize| code.len().checked_sub(n + 1).filter(|i| code[*i] == 0x02).map(|i| &code[i + 1..]);
        if let Some([op]) = tail(1) {
            match op {
                0x14 => return Some(Val::Null),
                0x15..=0x1e => return Some(Val::Int(*op as i64 - 0x16)),
                _ => {}
            }
        }
        if let Some([0x1f, n]) = tail(2) {
            return Some(Val::Int(*n as i8 as i64));
        }
        match tail(5) {
            Some([0x20, n @ ..]) => return Some(Val::Int(i32::from_le_bytes(n.try_into().ok()?) as i64)),
            Some([0x22, n @ ..]) => return Cursor(n).value(0x0c),
            Some([0x72, n @ .., 0x70]) => return self.literal(num(n, 0, 3)?).map(Val::Text),
            _ => {}
        }
        match tail(9) {
            Some([0x21, n @ ..]) => Cursor(n).value(0x0a),
            Some([0x23, n @ ..]) => Cursor(n).value(0x0d),
            _ => None,
        }
    }

    /// Llamadas a `Clase<X>.nombre`, con los textos que se escriben antes: X y textos.
    pub(crate) fn calls(&self, name: &str) -> Vec<(Token, Vec<String>)> {
        let mut out = vec![];
        for m in (1..=self.rows(METHOD)).map(|i| (METHOD, i)) {
            let Some(code) = self.code(m) else { continue };
            let mut texts = vec![];
            for i in 0..code.len().saturating_sub(4) {
                let Some(n) = num(code, i + 1, 3) else { break };
                if code[i] == 0x72 && code[i + 4] == 0x70 {
                    texts.extend(self.literal(n));
                } else if code[i] == 0x28 && code[i + 4] as usize == MEMBER_REF && self.name((MEMBER_REF, n)).is_some_and(|x| x == name) {
                    let of = self.any((MEMBER_REF, n), 0).and_then(|t| self.generic(t));
                    out.extend(of.map(|(_, x)| (x, std::mem::take(&mut texts))));
                }
            }
        }
        out
    }
}

fn decode(v: usize, bits: u32, l: &[usize]) -> Option<Token> {
    l.get(v & ((1 << bits) - 1)).map(|t| (*t, v >> bits))
}
