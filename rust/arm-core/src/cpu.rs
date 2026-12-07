/*!
 * A32 CPU state and step loop (B16 subset).
 *
 * This is the first slice of the Rust port, not the full core.  It exists to
 * pin the interface (`Bus`/`Trap`/`Host`/`Cpu`/`step`) and to prove a small
 * instruction subset against the JavaScript core, which is the oracle.
 *
 * Implemented classes
 * -------------------
 * - Conditions: all 16 A32 condition codes (`EQ`/`NE` exercised).
 * - `MOV`/`MOVW`/`MOVT` immediate.
 * - `ADD`/`SUB`/`CMP`, immediate and register (immediate shifts included).
 * - `B`/`BL` (conditional), with PC+8 read semantics.
 * - `LDR`/`STR` immediate word (pre/post index, add/subtract, writeback).
 * - `MUL` (flag-setting form).
 *
 * Anything else returns [`Trap::Undefined`]; nothing panics.  Guest exception
 * vector delivery, Thumb, load/store multiple, MMU translation, CP15, and
 * devices are deferred to B17–B19.
 */

use crate::bus::Bus;
use crate::trap::Trap;

/// The program counter register index.
pub const PC: usize = 15;
/// The link register index.
pub const LR: usize = 14;

/// A condition-code field value (bits 31:28).
pub type Cond = u8;

/// Which instruction the decoder recognised.  Used by the trace and tests; it
/// is deliberately small and stable, not an ISA-wide mnemonic table.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Op {
    /// `MOV r0, r0` / zero word treated as a no-op by the JS core.
    Nop,
    Movw,
    Movt,
    MovImm,
    AddImm,
    SubImm,
    CmpImm,
    AddReg,
    SubReg,
    CmpReg,
    Mul,
    Mla,
    B,
    Bl,
    LdrImm,
    StrImm,
}

impl Op {
    pub const fn name(self) -> &'static str {
        match self {
            Op::Nop => "nop",
            Op::Movw => "movw",
            Op::Movt => "movt",
            Op::MovImm => "mov_imm",
            Op::AddImm => "add_imm",
            Op::SubImm => "sub_imm",
            Op::CmpImm => "cmp_imm",
            Op::AddReg => "add_reg",
            Op::SubReg => "sub_reg",
            Op::CmpReg => "cmp_reg",
            Op::Mul => "mul",
            Op::Mla => "mla",
            Op::B => "b",
            Op::Bl => "bl",
            Op::LdrImm => "ldr_imm",
            Op::StrImm => "str_imm",
        }
    }
}

/// The architectural program status register fields this slice models.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Cpsr {
    pub n: bool,
    pub z: bool,
    pub c: bool,
    pub v: bool,
    pub i: bool,
    pub f: bool,
    pub t: bool,
    pub mode: u8,
}

impl Default for Cpsr {
    fn default() -> Self {
        Self {
            n: false,
            z: false,
            c: false,
            v: false,
            i: false,
            f: false,
            t: false,
            mode: 0x13, // SVC
        }
    }
}

impl Cpsr {
    pub const fn to_u32(&self) -> u32 {
        let mut value = (self.mode & 0x1f) as u32;
        if self.n {
            value |= 1 << 31;
        }
        if self.z {
            value |= 1 << 30;
        }
        if self.c {
            value |= 1 << 29;
        }
        if self.v {
            value |= 1 << 28;
        }
        if self.i {
            value |= 1 << 7;
        }
        if self.f {
            value |= 1 << 6;
        }
        if self.t {
            value |= 1 << 5;
        }
        value
    }

    pub const fn from_u32(value: u32) -> Self {
        Self {
            n: value & (1 << 31) != 0,
            z: value & (1 << 30) != 0,
            c: value & (1 << 29) != 0,
            v: value & (1 << 28) != 0,
            i: value & (1 << 7) != 0,
            f: value & (1 << 6) != 0,
            t: value & (1 << 5) != 0,
            mode: (value & 0x1f) as u8,
        }
    }
}

/// One retired instruction, returned by [`Cpu::step`] for tracing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StepInfo {
    pub inst: u32,
    pub op: Op,
}

/// A32 CPU state.
#[derive(Debug, Clone)]
pub struct Cpu {
    /// r0–r15.  During execution `regs[15]` is the address of the current
    /// instruction; reads of r15 return `regs[15] + 8`, matching the JS core.
    pub regs: [u32; 16],
    pub cpsr: Cpsr,
    next_pc: Option<u32>,
    carry_out: bool,
    overflow: bool,
}

impl Default for Cpu {
    fn default() -> Self {
        Self::new()
    }
}

impl Cpu {
    pub const fn new() -> Self {
        Self {
            regs: [0; 16],
            cpsr: Cpsr {
                n: false,
                z: false,
                c: false,
                v: false,
                i: false,
                f: false,
                t: false,
                mode: 0x13,
            },
            next_pc: None,
            carry_out: false,
            overflow: false,
        }
    }

    /// Set the PC directly (reset / loader convenience).
    pub fn set_pc(&mut self, pc: u32) {
        self.regs[PC] = pc;
        self.next_pc = None;
    }

    /// Fetch, decode, and execute one instruction.
    ///
    /// On success the PC has been committed (branch target or `pc + 4`) and
    /// the fetched word plus decoded class are returned.  On a trap the PC is
    /// left at the faulting instruction and no architectural state is
    /// committed.
    pub fn step<B: Bus + ?Sized>(&mut self, bus: &mut B) -> Result<StepInfo, Trap> {
        let pc = self.regs[PC];
        let inst = bus.read_u32(pc).map_err(|_| Trap::PrefetchAbort)?;
        self.next_pc = None;
        let op = self.execute(bus, inst, pc)?;
        self.regs[PC] = self.next_pc.take().unwrap_or_else(|| pc.wrapping_add(4));
        Ok(StepInfo { inst, op })
    }

    /// Register value as seen by an instruction (r15 reads as PC+8).
    #[inline]
    pub fn read_reg(&self, r: usize) -> u32 {
        if r == PC {
            self.regs[PC].wrapping_add(8)
        } else {
            self.regs[r]
        }
    }

    #[inline]
    fn write_reg(&mut self, r: usize, value: u32) {
        if r == PC {
            self.next_pc = Some(value);
        } else {
            self.regs[r] = value;
        }
    }

    fn execute<B: Bus + ?Sized>(&mut self, bus: &mut B, inst: u32, pc: u32) -> Result<Op, Trap> {
        // The JS core's `is_valid()` deliberately treats these two words as
        // no-ops before decoding.  Mirror that so the differential trace stays
        // comparable when a program runs through zeroed memory.
        if inst == 0 || inst == 0xe1a0_0000 {
            return Ok(Op::Nop);
        }

        let op = Self::decode(inst)?;
        let cond = (inst >> 28) as Cond;
        if Self::condition_passed(cond, self.cpsr) {
            self.exec(bus, op, inst, pc)?;
        }
        Ok(op)
    }

    /// Decode an instruction word into the implemented subset.
    fn decode(inst: u32) -> Result<Op, Trap> {
        let cond = (inst >> 28) as Cond;
        // 0b1111 is the unconditional/advanced-SIMD space, not implemented.
        if cond == 0xf {
            return Err(Trap::Undefined);
        }

        // B / BL: bits[27:25] == 101.
        if inst & 0x0e00_0000 == 0x0a00_0000 {
            return Ok(if inst & (1 << 24) != 0 { Op::Bl } else { Op::B });
        }

        // Data-processing (immediate): bits[27:25] == 001.
        if inst & 0x0e00_0000 == 0x0200_0000 {
            let opcode = (inst >> 21) & 0xf;
            let set_flags = inst & (1 << 20) != 0;
            return match opcode {
                0b0100 => Ok(Op::AddImm),
                0b0010 => Ok(Op::SubImm),
                0b1101 => Ok(Op::MovImm),
                // TST (1000) and CMP (1010) require S=1; the S=0 encodings
                // are the wide moves MOVW/MOVT.
                0b1000 if !set_flags => Ok(Op::Movw),
                0b1010 if set_flags => Ok(Op::CmpImm),
                0b1010 => Ok(Op::Movt),
                _ => Err(Trap::Undefined),
            };
        }

        // Load/store word, immediate offset: bits[27:25] == 010.
        if inst & 0x0e00_0000 == 0x0400_0000 {
            if inst & (1 << 22) != 0 {
                return Err(Trap::Undefined); // byte access is B17
            }
            return Ok(if inst & (1 << 20) != 0 {
                Op::LdrImm
            } else {
                Op::StrImm
            });
        }

        // MUL: bits[27:21] == 0, bits[7:4] == 1001.
        if inst & 0x0fe0_00f0 == 0x0000_0090 {
            return Ok(Op::Mul);
        }

        // MLA: bits[27:21] == 0000001, bits[7:4] == 1001.
        if inst & 0x0fe0_00f0 == 0x0020_0090 {
            return Ok(Op::Mla);
        }

        // Data-processing (register): bits[27:25] == 000, bit[4] == 0.
        if inst & 0x0e00_0000 == 0 && inst & 0x10 == 0 {
            let opcode = (inst >> 21) & 0xf;
            let set_flags = inst & (1 << 20) != 0;
            return match opcode {
                0b0100 => Ok(Op::AddReg),
                0b0010 => Ok(Op::SubReg),
                0b1010 if set_flags => Ok(Op::CmpReg),
                _ => Err(Trap::Undefined),
            };
        }

        Err(Trap::Undefined)
    }

    fn condition_passed(cond: Cond, cpsr: Cpsr) -> bool {
        let result = match cond >> 1 {
            0 => cpsr.z,
            1 => cpsr.c,
            2 => cpsr.n,
            3 => cpsr.v,
            4 => cpsr.c && !cpsr.z,
            5 => cpsr.n == cpsr.v,
            6 => cpsr.n == cpsr.v && !cpsr.z,
            7 => true,
            _ => false,
        };
        if cond & 1 != 0 {
            !result
        } else {
            result
        }
    }

    fn exec<B: Bus + ?Sized>(
        &mut self,
        bus: &mut B,
        op: Op,
        inst: u32,
        pc: u32,
    ) -> Result<(), Trap> {
        match op {
            Op::Nop => {}
            Op::Movw => {
                let rd = ((inst >> 12) & 0xf) as usize;
                let imm16 = (((inst >> 16) & 0xf) << 12) | (inst & 0xfff);
                self.write_reg(rd, imm16);
            }
            Op::Movt => {
                let rd = ((inst >> 12) & 0xf) as usize;
                let imm16 = (((inst >> 16) & 0xf) << 12) | (inst & 0xfff);
                let old = self.read_reg(rd);
                let value = (old & 0xffff) | (imm16 << 16);
                // The JS core writes `regs[d]` directly (no branch_to).
                self.regs[rd] = value;
            }
            Op::MovImm => {
                let set_flags = inst & (1 << 20) != 0;
                let rd = ((inst >> 12) & 0xf) as usize;
                let value = self.expand_imm_c(inst & 0xfff, self.cpsr.c);
                self.write_reg(rd, value);
                if set_flags && rd != PC {
                    self.set_apsr(value, false);
                }
            }
            Op::AddImm => {
                let set_flags = inst & (1 << 20) != 0;
                let rn = ((inst >> 16) & 0xf) as usize;
                let rd = ((inst >> 12) & 0xf) as usize;
                let imm = self.expand_imm(inst & 0xfff);
                let lhs = self.read_reg(rn);
                let value = self.add_with_carry(lhs, imm, 0);
                self.write_reg(rd, value);
                if set_flags && rd != PC {
                    self.set_apsr(value, true);
                }
            }
            Op::SubImm | Op::CmpImm => {
                let rn = ((inst >> 16) & 0xf) as usize;
                let rd = ((inst >> 12) & 0xf) as usize;
                let imm = self.expand_imm(inst & 0xfff);
                let lhs = self.read_reg(rn);
                let value = self.add_with_carry(lhs, !imm, 1);
                if op == Op::CmpImm {
                    self.set_apsr(value, true);
                } else {
                    self.write_reg(rd, value);
                    if inst & (1 << 20) != 0 && rd != PC {
                        self.set_apsr(value, true);
                    }
                }
            }
            Op::AddReg | Op::SubReg | Op::CmpReg => {
                let set_flags = inst & (1 << 20) != 0;
                let rn = ((inst >> 16) & 0xf) as usize;
                let rd = ((inst >> 12) & 0xf) as usize;
                let imm5 = (inst >> 7) & 0x1f;
                let shift_type = (inst >> 5) & 0x3;
                let rm = (inst & 0xf) as usize;

                let (kind, amount) = Self::decode_imm_shift(shift_type, imm5);
                let operand = self.read_reg(rm);
                let shifted = self.shift_c(operand, kind, amount, u32::from(self.cpsr.c));
                let lhs = self.read_reg(rn);
                let value = if op == Op::AddReg {
                    self.add_with_carry(lhs, shifted, 0)
                } else {
                    self.add_with_carry(lhs, !shifted, 1)
                };

                if op == Op::CmpReg {
                    self.set_apsr(value, true);
                } else {
                    self.write_reg(rd, value);
                    if set_flags && rd != PC {
                        self.set_apsr(value, true);
                    }
                }
            }
            Op::Mul => {
                let set_flags = inst & (1 << 20) != 0;
                let rd = ((inst >> 16) & 0xf) as usize;
                let rs = ((inst >> 8) & 0xf) as usize;
                let rm = (inst & 0xf) as usize;
                let lhs = self.read_reg(rm);
                let rhs = self.read_reg(rs);
                let result = lhs.wrapping_mul(rhs);
                // The JS core assigns `regs[d]` directly.  ARMv7 leaves C/V
                // unchanged for MUL; N/Z are set only when S=1.
                self.regs[rd] = result;
                if set_flags {
                    self.cpsr.n = result >> 31 != 0;
                    self.cpsr.z = result == 0;
                }
            }
            Op::Mla => {
                let set_flags = inst & (1 << 20) != 0;
                let rd = ((inst >> 16) & 0xf) as usize;
                let rn = ((inst >> 12) & 0xf) as usize; // addend
                let rs = ((inst >> 8) & 0xf) as usize;
                let rm = (inst & 0xf) as usize;
                let product = self.read_reg(rm).wrapping_mul(self.read_reg(rs));
                let result = product.wrapping_add(self.read_reg(rn));
                self.regs[rd] = result;
                if set_flags {
                    self.cpsr.n = result >> 31 != 0;
                    self.cpsr.z = result == 0;
                }
            }
            Op::B | Op::Bl => {
                let imm26 = (inst & 0x00ff_ffff) << 2;
                let imm32 = if imm26 & 0x0200_0000 != 0 {
                    imm26 | 0xfc00_0000
                } else {
                    imm26
                };
                if op == Op::Bl {
                    self.write_reg(LR, pc.wrapping_add(4));
                }
                self.next_pc = Some(pc.wrapping_add(8).wrapping_add(imm32));
            }
            Op::LdrImm | Op::StrImm => {
                let pre_index = inst & (1 << 24) != 0;
                let add = inst & (1 << 23) != 0;
                // Post-indexed forms write back even though W is encoded 0.
                let writeback = !pre_index || inst & (1 << 21) != 0;
                let load = op == Op::LdrImm;
                let rn = ((inst >> 16) & 0xf) as usize;
                let rt = ((inst >> 12) & 0xf) as usize;
                let imm12 = inst & 0xfff;

                let base = self.read_reg(rn);
                let offset_addr = if add {
                    base.wrapping_add(imm12)
                } else {
                    base.wrapping_sub(imm12)
                };
                let address = if pre_index { offset_addr } else { base };

                if load {
                    let data = bus.read_u32(address).map_err(|_| Trap::DataAbort)?;
                    if writeback {
                        self.write_reg(rn, offset_addr);
                    }
                    self.write_reg(rt, data);
                } else {
                    let value = self.read_reg(rt);
                    bus.write_u32(address, value).map_err(|_| Trap::DataAbort)?;
                    if writeback {
                        self.write_reg(rn, offset_addr);
                    }
                }
            }
        }
        Ok(())
    }

    // --- flag / shift helpers -------------------------------------------------

    fn set_apsr(&mut self, value: u32, set_overflow: bool) {
        self.cpsr.n = value >> 31 != 0;
        self.cpsr.z = value == 0;
        self.cpsr.c = self.carry_out;
        if set_overflow {
            self.cpsr.v = self.overflow;
        }
    }

    fn add_with_carry(&mut self, x: u32, y: u32, carry_in: u32) -> u32 {
        let unsigned_sum = u64::from(x) + u64::from(y) + u64::from(carry_in);
        let result = unsigned_sum as u32;
        self.carry_out = unsigned_sum > u64::from(u32::MAX);
        let signed_sum = i64::from(x as i32) + i64::from(y as i32) + i64::from(carry_in);
        self.overflow = i64::from(result as i32) != signed_sum;
        result
    }

    fn expand_imm_c(&mut self, imm12: u32, carry_in: bool) -> u32 {
        let unrotated = imm12 & 0xff;
        let amount = 2 * ((imm12 >> 8) & 0xf);
        if amount == 0 {
            self.carry_out = carry_in;
            return unrotated;
        }
        self.ror_c(unrotated, amount)
    }

    fn expand_imm(&mut self, imm12: u32) -> u32 {
        self.expand_imm_c(imm12, self.cpsr.c)
    }

    fn ror_c(&mut self, value: u32, amount: u32) -> u32 {
        let result = value.rotate_right(amount & 0x1f);
        self.carry_out = result >> 31 != 0;
        result
    }

    /// Decode the immediate-shift fields `type`/`imm5` into `(kind, amount)`.
    /// Kind 3 is RRX; kind 4 is ROR (mirrors the JS core's split).
    fn decode_imm_shift(shift_type: u32, imm5: u32) -> (u32, u32) {
        match shift_type {
            0 => (0, imm5),
            1 | 2 => (shift_type, if imm5 == 0 { 32 } else { imm5 }),
            3 => {
                if imm5 == 0 {
                    (3, 1)
                } else {
                    (4, imm5)
                }
            }
            _ => (0, 0),
        }
    }

    fn shift_c(&mut self, value: u32, kind: u32, amount: u32, carry_in: u32) -> u32 {
        if amount == 0 {
            self.carry_out = carry_in != 0;
            return value;
        }
        match kind {
            0 => {
                // LSL
                if amount < 32 {
                    self.carry_out = (value >> (32 - amount)) & 1 != 0;
                    value << amount
                } else {
                    self.carry_out = amount == 32 && value & 1 != 0;
                    0
                }
            }
            1 => {
                // LSR
                if amount < 32 {
                    self.carry_out = (value >> (amount - 1)) & 1 != 0;
                    value >> amount
                } else if amount == 32 {
                    self.carry_out = value >> 31 != 0;
                    0
                } else {
                    self.carry_out = false;
                    0
                }
            }
            2 => {
                // ASR
                if amount < 32 {
                    self.carry_out = (value >> (amount - 1)) & 1 != 0;
                    ((value as i32) >> amount) as u32
                } else {
                    self.carry_out = value >> 31 != 0;
                    ((value as i32) >> 31) as u32
                }
            }
            3 => {
                // RRX
                self.carry_out = value & 1 != 0;
                (carry_in << 31) | (value >> 1)
            }
            _ => {
                // ROR
                self.ror_c(value, amount)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bus::Memory;

    const BASE: u32 = 0x100;

    fn run(words: &[u32], steps: usize, regs: &[(usize, u32)], cpsr: u32) -> (Cpu, Memory<0x1000>) {
        let mut cpu = Cpu::new();
        cpu.cpsr = Cpsr::from_u32(cpsr);
        for &(index, value) in regs {
            cpu.regs[index] = value;
        }
        cpu.set_pc(BASE);
        let mut mem = Memory::<0x1000>::new();
        mem.load_words(BASE, words);
        for _ in 0..steps {
            cpu.step(&mut mem).expect("instruction must retire");
        }
        (cpu, mem)
    }

    #[test]
    fn movw_movt_build_constant() {
        let (cpu, _) = run(&[0xe301_0234, 0xe345_0678], 2, &[], 0x13);
        assert_eq!(cpu.regs[0], 0x5678_1234);
        assert_eq!(cpu.regs[PC], BASE + 8);
    }

    #[test]
    fn mov_immediate_sets_flags_and_rotation_carry() {
        // MOVS r0, #0xff ror 8  -> 0xff000000, C = 1
        // MOVS r1, #1 ror 24    -> 0x00000100, C = 0
        let (cpu, _) = run(
            &[0xe3b0_04ff, 0xe3b0_1c01],
            2,
            &[],
            0x3000_0013, // C=1, V=1, SVC
        );
        assert_eq!(cpu.regs[0], 0xff00_0000);
        assert_eq!(cpu.regs[1], 0x0000_0100);
        assert_eq!(cpu.cpsr.to_u32(), 0x1000_0013); // N=0 Z=0 C=0 V=1
    }

    #[test]
    fn add_immediate_sets_carry_and_overflow() {
        // ADDS r2, r0, r1 with 0xffffffff + 1 -> 0, C=1, Z=1
        // ADDS r5, r3, r4 with 0x7fffffff + 1 -> 0x80000000, N=1, V=1
        let (cpu, _) = run(
            &[0xe090_2001, 0xe093_5004],
            2,
            &[(0, 0xffff_ffff), (1, 1), (3, 0x7fff_ffff), (4, 1)],
            0x13,
        );
        assert_eq!(cpu.regs[2], 0);
        assert_eq!(cpu.regs[5], 0x8000_0000);
        assert_eq!(cpu.cpsr.to_u32(), 0x9000_0013); // N=1 C=0 V=1 Z=0
    }

    #[test]
    fn sub_and_cmp_report_borrow() {
        // SUBS r2, r0, r1 (0 - 1) -> 0xffffffff, C=0 (borrow), N=1
        // CMP r0, r1 -> same flags
        let (cpu, _) = run(&[0xe050_2001, 0xe150_0001], 2, &[(0, 0), (1, 1)], 0x13);
        assert_eq!(cpu.regs[2], 0xffff_ffff);
        assert_eq!(cpu.cpsr.to_u32(), 0x8000_0013); // N=1 Z=0 C=0 V=0
    }

    #[test]
    fn add_register_with_immediate_shift() {
        // ADD r0, r1, r2 LSL #3 -> 3 + (5 << 3) = 43
        // SUB r3, r4, r5 LSR #2 -> 0x10 - (0x20 >> 2) = 8
        let (cpu, _) = run(
            &[0xe081_0182, 0xe044_3125],
            2,
            &[(1, 3), (2, 5), (4, 0x10), (5, 0x20)],
            0x13,
        );
        assert_eq!(cpu.regs[0], 43);
        assert_eq!(cpu.regs[3], 8);
        assert_eq!(cpu.cpsr.to_u32(), 0x13); // no S bits: flags unchanged
    }

    #[test]
    fn mul_sets_nz_and_leaves_cv() {
        // MULS r0, r1, r2 -> 2 * 3 = 6 (Z=0)
        // MUL  r3, r4, r5 -> 3 * 4 = 12
        let (cpu, _) = run(
            &[0xe010_0291, 0xe003_0594],
            2,
            &[(1, 2), (2, 3), (4, 3), (5, 4)],
            0x13,
        );
        assert_eq!(cpu.regs[0], 6);
        assert_eq!(cpu.regs[3], 12);
        assert_eq!(cpu.cpsr.to_u32(), 0x13);
    }

    #[test]
    fn mul_zero_product_sets_z() {
        // ARMv7: MULS with a zero product sets Z.  The JS core has a Z-flag
        // bug here (it compares a Number64 object to 0), so this case is
        // intentionally excluded from the differential corpus.
        let (cpu, _) = run(&[0xe010_0291], 1, &[(1, 0x1_0000), (2, 0x1_0000)], 0x13);
        assert_eq!(cpu.regs[0], 0);
        assert_eq!(cpu.cpsr.to_u32(), 0x4000_0013); // Z=1
    }

    #[test]
    fn conditional_branch_taken_skips_word() {
        // BEQ +0 at 0x108 targets PC+8 = 0x110, skipping 0x10c.
        let (cpu, _) = run(
            &[
                0xe3a0_0000, // MOV r0, #0
                0xe350_0000, // CMP r0, #0  (Z=1)
                0x0a00_0000, // BEQ 0x110
                0xe3a0_1001, // MOV r1, #1 (skipped)
                0xe3a0_2002, // MOV r2, #2
            ],
            4,
            &[],
            0x13,
        );
        assert_eq!(cpu.regs[0], 0);
        assert_eq!(cpu.regs[1], 0);
        assert_eq!(cpu.regs[2], 2);
        assert_eq!(cpu.regs[PC], BASE + 0x14);
    }

    #[test]
    fn conditional_execution_respects_flags() {
        // MOVS r0,#0 sets Z; MOVEQ runs, MOVNE does not.
        let (cpu, _) = run(&[0xe3b0_0000, 0x03a0_1002, 0x13a0_2003], 3, &[], 0x13);
        assert_eq!(cpu.regs[1], 2);
        assert_eq!(cpu.regs[2], 0);
    }

    #[test]
    fn bl_links_and_b_branches_back() {
        // 0x100 BL 0x108 -> LR=0x104
        // 0x108 MOV r0,#1; 0x10c MOV r1,#2; 0x110 B 0x104; 0x104 MOV r2,#3
        let (cpu, _) = run(
            &[
                0xeb00_0000,
                0xe3a0_2003,
                0xe3a0_0001,
                0xe3a0_1002,
                0xeaff_fffb,
            ],
            5,
            &[],
            0x13,
        );
        assert_eq!(cpu.regs[LR], BASE + 4);
        assert_eq!(cpu.regs[0], 1);
        assert_eq!(cpu.regs[1], 2);
        assert_eq!(cpu.regs[2], 3);
        assert_eq!(cpu.regs[PC], BASE + 8);
    }

    #[test]
    fn ldr_str_immediate_pre_post_writeback() {
        // STR r0,[r1,#4]; LDR r2,[r1,#4]; LDR r3,[r1],#4; STR r2,[r1,#-4]!
        let (cpu, mem) = run(
            &[
                0xe3a0_00aa,
                0xe581_0004,
                0xe591_2004,
                0xe491_3004,
                0xe521_2004,
            ],
            5,
            &[(1, 0x200)],
            0x13,
        );
        assert_eq!(cpu.regs[1], 0x200);
        assert_eq!(cpu.regs[2], 0xaa);
        // The post-indexed LDR reads the old base (0x200), which is still
        // zero at that point; the final store then fills it.
        assert_eq!(cpu.regs[3], 0);

        let mut check = mem;
        assert_eq!(check.read_u32(0x200).unwrap(), 0xaa);
        assert_eq!(check.read_u32(0x204).unwrap(), 0xaa);
    }

    #[test]
    fn unsupported_instruction_traps_without_advancing() {
        // AND r0, r0, r0 is outside the B16 subset.
        let mut cpu = Cpu::new();
        cpu.set_pc(BASE);
        let mut mem = Memory::<0x1000>::new();
        mem.load_words(BASE, &[0xe000_0000]);
        assert_eq!(cpu.step(&mut mem), Err(Trap::Undefined));
        assert_eq!(cpu.regs[PC], BASE);
    }

    #[test]
    fn zero_word_is_a_nop_like_the_js_core() {
        let (cpu, _) = run(&[0], 1, &[], 0x13);
        assert_eq!(cpu.regs[PC], BASE + 4);
    }

    #[test]
    fn fetch_abort_is_reported() {
        let mut cpu = Cpu::new();
        cpu.set_pc(0x8000); // outside the 0x1000-byte memory
        let mut mem = Memory::<0x1000>::new();
        assert_eq!(cpu.step(&mut mem), Err(Trap::PrefetchAbort));
        assert_eq!(cpu.regs[PC], 0x8000);
    }
}
