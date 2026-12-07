//! `arm-cli` — run one A32 micro-program under `arm-core` and print a trace.
//!
//! Input (stdin, or a path as the first argument) is a small JSON object:
//!
//! ```json
//! {
//!   "entry": 256,
//!   "regs": {"0": 0, "1": 512},
//!   "cpsr": 19,
//!   "words": ["e3a00001", "e5810000"],
//!   "steps": 2,
//!   "mem": {"512": 305419896}
//! }
//! ```
//!
//! `words` are loaded little-endian at `entry` (default `0x100`).  `regs`,
//! `cpsr`, and `mem` values accept decimal numbers or `0x`-prefixed strings.
//! `steps` defaults to the number of words.  Output is a JSON trace of the
//! post-step architectural state plus every byte written by a guest store.
//!
//! This is a std-only development tool; it has no serde dependency and should
//! not grow into the emulator itself.

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::io::Read;
use std::process::ExitCode;

use arm_core::bus::{Bus, Memory};
use arm_core::cpu::Cpsr;
use arm_core::{Cpu, Trap, PC};

const MEM_SIZE: usize = 0x10000;
const DEFAULT_ENTRY: u32 = 0x100;

// ---------------------------------------------------------------------------
// Minimal JSON reader (objects, arrays, integers, strings, bools, null)
// ---------------------------------------------------------------------------

#[derive(Debug, Clone)]
#[allow(dead_code)]
enum Json {
    Null,
    Bool(bool),
    Num(i64),
    Str(String),
    Arr(Vec<Json>),
    Obj(BTreeMap<String, Json>),
}

struct Parser<'a> {
    bytes: &'a [u8],
    pos: usize,
}

impl<'a> Parser<'a> {
    fn new(text: &'a str) -> Self {
        Self {
            bytes: text.as_bytes(),
            pos: 0,
        }
    }

    fn parse(mut self) -> Result<Json, String> {
        self.skip_ws();
        let value = self.value()?;
        self.skip_ws();
        if self.pos != self.bytes.len() {
            return Err(format!("trailing input at byte {}", self.pos));
        }
        Ok(value)
    }

    fn skip_ws(&mut self) {
        while let Some(b' ' | b'\t' | b'\n' | b'\r') = self.peek() {
            self.pos += 1;
        }
    }

    fn peek(&self) -> Option<u8> {
        self.bytes.get(self.pos).copied()
    }

    fn bump(&mut self) -> Option<u8> {
        let byte = self.peek()?;
        self.pos += 1;
        Some(byte)
    }

    fn value(&mut self) -> Result<Json, String> {
        match self.peek() {
            Some(b'{') => self.object(),
            Some(b'[') => self.array(),
            Some(b'"') => self.string().map(Json::Str),
            Some(b't') => self.keyword("true", Json::Bool(true)),
            Some(b'f') => self.keyword("false", Json::Bool(false)),
            Some(b'n') => self.keyword("null", Json::Null),
            Some(b'-' | b'0'..=b'9') => self.number(),
            other => Err(format!("unexpected byte {:?} at {}", other, self.pos)),
        }
    }

    fn keyword(&mut self, word: &str, value: Json) -> Result<Json, String> {
        if self.bytes[self.pos..].starts_with(word.as_bytes()) {
            self.pos += word.len();
            Ok(value)
        } else {
            Err(format!("invalid literal at byte {}", self.pos))
        }
    }

    fn object(&mut self) -> Result<Json, String> {
        self.pos += 1; // '{'
        let mut map = BTreeMap::new();
        self.skip_ws();
        if self.peek() == Some(b'}') {
            self.pos += 1;
            return Ok(Json::Obj(map));
        }
        loop {
            self.skip_ws();
            let key = self.string()?;
            self.skip_ws();
            if self.bump() != Some(b':') {
                return Err(format!("expected ':' at byte {}", self.pos));
            }
            self.skip_ws();
            let value = self.value()?;
            map.insert(key, value);
            self.skip_ws();
            match self.bump() {
                Some(b',') => continue,
                Some(b'}') => break,
                _ => return Err(format!("expected ',' or '}}' at byte {}", self.pos)),
            }
        }
        Ok(Json::Obj(map))
    }

    fn array(&mut self) -> Result<Json, String> {
        self.pos += 1; // '['
        let mut items = Vec::new();
        self.skip_ws();
        if self.peek() == Some(b']') {
            self.pos += 1;
            return Ok(Json::Arr(items));
        }
        loop {
            self.skip_ws();
            items.push(self.value()?);
            self.skip_ws();
            match self.bump() {
                Some(b',') => continue,
                Some(b']') => break,
                _ => return Err(format!("expected ',' or ']' at byte {}", self.pos)),
            }
        }
        Ok(Json::Arr(items))
    }

    fn string(&mut self) -> Result<String, String> {
        if self.bump() != Some(b'"') {
            return Err(format!("expected string at byte {}", self.pos));
        }
        let mut out = String::new();
        loop {
            match self.bump() {
                None => return Err("unterminated string".into()),
                Some(b'"') => return Ok(out),
                Some(b'\\') => match self.bump() {
                    Some(b'"') => out.push('"'),
                    Some(b'\\') => out.push('\\'),
                    Some(b'/') => out.push('/'),
                    Some(b'b') => out.push('\u{0008}'),
                    Some(b'f') => out.push('\u{000c}'),
                    Some(b'n') => out.push('\n'),
                    Some(b'r') => out.push('\r'),
                    Some(b't') => out.push('\t'),
                    Some(b'u') => {
                        let mut code = 0u32;
                        for _ in 0..4 {
                            let digit = self
                                .bump()
                                .and_then(|b| (b as char).to_digit(16))
                                .ok_or_else(|| "bad \\u escape".to_string())?;
                            code = (code << 4) | digit;
                        }
                        let ch = char::from_u32(code)
                            .ok_or_else(|| "invalid unicode escape".to_string())?;
                        out.push(ch);
                    }
                    _ => return Err("bad escape".into()),
                },
                Some(byte) if byte < 0x80 => out.push(byte as char),
                Some(_) => return Err("non-ASCII string byte".into()),
            }
        }
    }

    fn number(&mut self) -> Result<Json, String> {
        let start = self.pos;
        if self.peek() == Some(b'-') {
            self.pos += 1;
        }
        while let Some(b'0'..=b'9') = self.peek() {
            self.pos += 1;
        }
        let text = std::str::from_utf8(&self.bytes[start..self.pos])
            .map_err(|_| "invalid number".to_string())?;
        text.parse::<i64>()
            .map(Json::Num)
            .map_err(|_| format!("invalid integer {:?}", text))
    }
}

fn parse_u32(value: &Json) -> Option<u32> {
    match value {
        Json::Num(n) if *n >= 0 && *n <= i64::from(u32::MAX) => Some(*n as u32),
        Json::Str(s) => parse_u32_str(s),
        _ => None,
    }
}

fn parse_u32_str(text: &str) -> Option<u32> {
    let text = text.trim();
    if let Some(hex) = text.strip_prefix("0x").or_else(|| text.strip_prefix("0X")) {
        u32::from_str_radix(hex, 16).ok()
    } else {
        text.parse::<u32>().ok()
    }
}

/// `words` are documented as hex, so a bare string (no `0x`) is base 16.
fn parse_word(value: &Json) -> Option<u32> {
    match value {
        Json::Num(n) if *n >= 0 && *n <= i64::from(u32::MAX) => Some(*n as u32),
        Json::Str(text) => {
            let text = text.trim();
            if let Some(hex) = text.strip_prefix("0x").or_else(|| text.strip_prefix("0X")) {
                u32::from_str_radix(hex, 16).ok()
            } else {
                u32::from_str_radix(text, 16).ok()
            }
        }
        _ => None,
    }
}

fn as_object(value: &Json) -> Result<&BTreeMap<String, Json>, String> {
    match value {
        Json::Obj(map) => Ok(map),
        _ => Err("expected a JSON object".into()),
    }
}

// ---------------------------------------------------------------------------
// Program + tracing
// ---------------------------------------------------------------------------

struct Program {
    entry: u32,
    regs: [u32; 16],
    cpsr: u32,
    words: Vec<u32>,
    steps: usize,
    mem: Vec<(u32, u32)>,
}

impl Program {
    fn from_json(root: &Json) -> Result<Self, String> {
        let map = as_object(root)?;
        let entry = map
            .get("entry")
            .and_then(parse_u32)
            .unwrap_or(DEFAULT_ENTRY);

        let mut regs = [0u32; 16];
        if let Some(value) = map.get("regs") {
            for (key, item) in as_object(value)? {
                let index =
                    parse_reg_index(key).ok_or_else(|| format!("bad register name {:?}", key))?;
                regs[index] =
                    parse_u32(item).ok_or_else(|| format!("bad register value for {:?}", key))?;
            }
        }

        let cpsr = map
            .get("cpsr")
            .and_then(parse_u32)
            .unwrap_or_else(|| Cpsr::default().to_u32());

        let mut words = Vec::new();
        if let Some(value) = map.get("words") {
            match value {
                Json::Arr(items) => {
                    for item in items {
                        words.push(
                            parse_word(item).ok_or_else(|| "bad word in `words`".to_string())?,
                        );
                    }
                }
                _ => return Err("`words` must be an array".into()),
            }
        }

        let steps = match map.get("steps") {
            Some(value) => parse_u32(value)
                .map(|n| n as usize)
                .ok_or_else(|| "`steps` must be a non-negative integer".to_string())?,
            None => words.len(),
        };

        let mut mem = Vec::new();
        if let Some(value) = map.get("mem") {
            for (key, item) in as_object(value)? {
                let addr =
                    parse_u32_str(key).ok_or_else(|| format!("bad memory address {:?}", key))?;
                let word =
                    parse_u32(item).ok_or_else(|| format!("bad memory value for {:?}", key))?;
                mem.push((addr, word));
            }
        }

        Ok(Self {
            entry,
            regs,
            cpsr,
            words,
            steps,
            mem,
        })
    }
}

fn parse_reg_index(key: &str) -> Option<usize> {
    let digits = key
        .strip_prefix('r')
        .or_else(|| key.strip_prefix('R'))
        .unwrap_or(key);
    let index = digits.parse::<usize>().ok()?;
    if index < 16 {
        Some(index)
    } else {
        None
    }
}

/// A `Bus` that records every guest byte write in address order.
struct Tracked {
    mem: Memory<MEM_SIZE>,
    writes: BTreeMap<u32, u8>,
}

impl Bus for Tracked {
    fn read_u8(&mut self, addr: u32) -> Result<u8, Trap> {
        self.mem.read_u8(addr)
    }

    fn write_u8(&mut self, addr: u32, value: u8) -> Result<(), Trap> {
        self.mem.write_u8(addr, value)?;
        self.writes.insert(addr, value);
        Ok(())
    }
}

struct Record {
    step: usize,
    inst: u32,
    op: &'static str,
    regs: [u32; 16],
    cpsr: u32,
    pc: u32,
    mem: Vec<(u32, u8)>,
}

fn trace(records: &[Record]) -> String {
    let mut out = String::from("{\"steps\":[");
    for (i, record) in records.iter().enumerate() {
        if i != 0 {
            out.push(',');
        }
        let _ = write!(
            out,
            "{{\"step\":{},\"inst\":\"{:08x}\",\"op\":\"{}\",\"regs\":[",
            record.step, record.inst, record.op
        );
        for (r, value) in record.regs.iter().enumerate() {
            if r != 0 {
                out.push(',');
            }
            let _ = write!(out, "\"{:08x}\"", value);
        }
        let _ = write!(
            out,
            "],\"cpsr\":\"{:08x}\",\"pc\":\"{:08x}\",\"mem\":{{",
            record.cpsr, record.pc
        );
        for (j, (addr, value)) in record.mem.iter().enumerate() {
            if j != 0 {
                out.push(',');
            }
            let _ = write!(out, "\"{:08x}\":\"{:02x}\"", addr, value);
        }
        out.push_str("}}");
    }
    out.push_str("]}");
    out
}

fn run(program: &Program) -> Result<String, String> {
    let mut cpu = Cpu::new();
    cpu.cpsr = Cpsr::from_u32(program.cpsr);
    cpu.regs = program.regs;
    cpu.set_pc(program.entry);

    let mut mem = Memory::<MEM_SIZE>::new();
    mem.load_words(program.entry, &program.words);
    for &(addr, word) in &program.mem {
        mem.write_u32(addr, word)
            .map_err(|_| format!("initial memory write out of range at {:#x}", addr))?;
    }
    let mut bus = Tracked {
        mem,
        writes: BTreeMap::new(),
    };

    let mut records = Vec::with_capacity(program.steps);
    for step in 1..=program.steps {
        match cpu.step(&mut bus) {
            Ok(info) => records.push(Record {
                step,
                inst: info.inst,
                op: info.op.name(),
                regs: cpu.regs,
                cpsr: cpu.cpsr.to_u32(),
                pc: cpu.regs[PC],
                mem: bus.writes.iter().map(|(&a, &v)| (a, v)).collect(),
            }),
            Err(trap) => {
                return Err(format!(
                    "trap {} at step {} (pc {:#010x}, {} writes)",
                    trap.name(),
                    step,
                    cpu.regs[PC],
                    bus.writes.len()
                ));
            }
        }
    }

    Ok(trace(&records))
}

fn main() -> ExitCode {
    let mut args = std::env::args().skip(1);
    let input = match args.next() {
        Some(path) if path != "-" => match std::fs::read_to_string(&path) {
            Ok(text) => text,
            Err(err) => {
                eprintln!("arm-cli: cannot read {}: {}", path, err);
                return ExitCode::from(2);
            }
        },
        _ => {
            let mut text = String::new();
            if let Err(err) = std::io::stdin().read_to_string(&mut text) {
                eprintln!("arm-cli: cannot read stdin: {}", err);
                return ExitCode::from(2);
            }
            text
        }
    };

    let parsed = match Parser::new(&input).parse() {
        Ok(value) => value,
        Err(err) => {
            eprintln!("arm-cli: bad JSON: {}", err);
            return ExitCode::from(2);
        }
    };
    let program = match Program::from_json(&parsed) {
        Ok(program) => program,
        Err(err) => {
            eprintln!("arm-cli: bad program: {}", err);
            return ExitCode::from(2);
        }
    };

    match run(&program) {
        Ok(output) => {
            println!("{}", output);
            ExitCode::SUCCESS
        }
        Err(err) => {
            eprintln!("arm-cli: {}", err);
            ExitCode::from(3)
        }
    }
}
