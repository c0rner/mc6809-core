//   Copyright 2026 Martin Åkesson
//
//   Licensed under the Apache License, Version 2.0 (the "License");
//   you may not use this file except in compliance with the License.
//   You may obtain a copy of the License at
//
//       http://www.apache.org/licenses/LICENSE-2.0
//
//   Unless required by applicable law or agreed to in writing, software
//   distributed under the License is distributed on an "AS IS" BASIS,
//   WITHOUT WARRANTIES OR CONDITIONS OF ANY KIND, either express or implied.
//   See the License for the specific language governing permissions and
//   limitations under the License.

//! Integration tests for the CPU — load short programs and verify behavior.

use std::{println, vec::Vec};

use crate::{
    BusSignals, ConditionCodes, Cpu, Memory, Registers,
    registers::{CC_C, CC_E, CC_F, CC_H, CC_I, CC_N},
};

/// Simple 64KB flat RAM mem for testing.
struct TestMem {
    mem: [u8; 65536],
    reads: Vec<u16>,
    writes: Vec<(u16, u8)>,
}

impl TestMem {
    fn new() -> Self {
        Self {
            mem: [0u8; 65536],
            reads: Vec::new(),
            writes: Vec::new(),
        }
    }

    fn set_reset_vector(&mut self, addr: u16) {
        self.mem[0xFFFE] = (addr >> 8) as u8;
        self.mem[0xFFFF] = addr as u8;
    }

    /// Write a sequence of bytes starting at the given address.
    fn write_bytes(&mut self, addr: u16, bytes: &[u8]) {
        let start = addr as usize;
        self.mem[start..start + bytes.len()].copy_from_slice(bytes);
    }
}

impl Memory for TestMem {
    fn read(&mut self, addr: u16) -> u8 {
        let value = self.peek(addr);
        self.reads.push(addr);
        println!("TestBus: Read {:04X} = {:02X}", addr, value);
        value
    }

    fn peek(&self, addr: u16) -> u8 {
        self.mem[addr as usize]
    }

    fn write(&mut self, addr: u16, val: u8) {
        println!("TestBus: Write {:04X} = {:02X}", addr, val);
        self.writes.push((addr, val));
        self.mem[addr as usize] = val;
    }
}

fn setup(program: &[u8], start: u16) -> (Cpu, TestMem) {
    let mut mem = TestMem::new();
    mem.set_reset_vector(start);
    mem.write_bytes(start, program);
    let mut cpu = Cpu::new();
    cpu.reset(&mut mem);
    (cpu, mem)
}

// ---- Basic instruction tests ----

#[test]
fn nop_advances_pc() {
    let (mut cpu, mut mem) = setup(&[0x12], 0x0400); // NOP
    let cyc = cpu.step(&mut mem);
    assert_eq!(cpu.registers().pc, 0x0401);
    assert_eq!(cyc, 2);
}

#[test]
fn lda_immediate() {
    let (mut cpu, mut mem) = setup(&[0x86, 0x42], 0x0400); // LDA #$42
    cpu.step(&mut mem);
    assert_eq!(cpu.registers().a(), 0x42);
    assert!(!cpu.registers().cc.zero());
    assert!(!cpu.registers().cc.negative());
}

#[test]
fn peek_preserves_clear_on_read_status() {
    const STATUS_ADDR: u16 = 0x20;
    const IRQ_PENDING: u8 = 0x80;

    struct StatusBus {
        status: u8,
    }

    impl Memory for StatusBus {
        fn read(&mut self, addr: u16) -> u8 {
            if addr == STATUS_ADDR {
                return core::mem::take(&mut self.status);
            }
            self.peek(addr)
        }

        fn peek(&self, addr: u16) -> u8 {
            match addr {
                0 => 0x96, // LDA direct
                1 => STATUS_ADDR as u8,
                STATUS_ADDR => self.status,
                _ => panic!("unexpected read at {addr:04X}"),
            }
        }

        fn write(&mut self, addr: u16, _val: u8) {
            panic!("unexpected write at {addr:04X}");
        }
    }

    let mut bus = StatusBus {
        status: IRQ_PENDING,
    };
    let mut cpu = Cpu::new();

    assert_eq!(bus.peek(STATUS_ADDR), IRQ_PENDING);
    assert_eq!(bus.status, IRQ_PENDING);

    cpu.step(&mut bus);
    assert_eq!(cpu.registers().a(), IRQ_PENDING);
    assert_eq!(bus.status, 0);
}

#[test]
fn ldb_immediate() {
    let (mut cpu, mut mem) = setup(&[0xC6, 0xFF], 0x0400); // LDB #$FF
    cpu.step(&mut mem);
    assert_eq!(cpu.registers().b(), 0xFF);
    assert!(cpu.registers().cc.negative());
}

#[test]
fn ldd_immediate() {
    let (mut cpu, mut mem) = setup(&[0xCC, 0x12, 0x34], 0x0400); // LDD #$1234
    cpu.step(&mut mem);
    assert_eq!(cpu.registers().d, 0x1234);
    assert_eq!(cpu.registers().a(), 0x12);
    assert_eq!(cpu.registers().b(), 0x34);
}

#[test]
fn ldx_immediate() {
    let (mut cpu, mut mem) = setup(&[0x8E, 0xAB, 0xCD], 0x0400); // LDX #$ABCD
    cpu.step(&mut mem);
    assert_eq!(cpu.registers().x, 0xABCD);
}

#[test]
fn sta_direct() {
    // LDA #$42, STA $10 (DP=0, so address $0010)
    let (mut cpu, mut mem) = setup(&[0x86, 0x42, 0x97, 0x10], 0x0400);
    cpu.step(&mut mem); // LDA
    cpu.step(&mut mem); // STA
    assert_eq!(mem.mem[0x0010], 0x42);
}

#[test]
fn adda_immediate() {
    // LDA #$10, ADDA #$20
    let (mut cpu, mut mem) = setup(&[0x86, 0x10, 0x8B, 0x20], 0x0400);
    cpu.step(&mut mem);
    cpu.step(&mut mem);
    assert_eq!(cpu.registers().a(), 0x30);
}

#[test]
fn suba_immediate() {
    // LDA #$30, SUBA #$10
    let (mut cpu, mut mem) = setup(&[0x86, 0x30, 0x80, 0x10], 0x0400);
    cpu.step(&mut mem);
    cpu.step(&mut mem);
    assert_eq!(cpu.registers().a(), 0x20);
}

#[test]
fn cmpa_immediate_flags() {
    // LDA #$42, CMPA #$42 → Z set
    let (mut cpu, mut mem) = setup(&[0x86, 0x42, 0x81, 0x42], 0x0400);
    cpu.step(&mut mem);
    cpu.step(&mut mem);
    assert!(cpu.registers().cc.zero());
    assert_eq!(cpu.registers().a(), 0x42); // CMP doesn't change A
}

#[test]
fn anda_immediate() {
    // LDA #$FF, ANDA #$0F
    let (mut cpu, mut mem) = setup(&[0x86, 0xFF, 0x84, 0x0F], 0x0400);
    cpu.step(&mut mem);
    cpu.step(&mut mem);
    assert_eq!(cpu.registers().a(), 0x0F);
    assert!(!cpu.registers().cc.overflow());
}

#[test]
fn ora_immediate() {
    // LDA #$F0, ORA #$0F
    let (mut cpu, mut mem) = setup(&[0x86, 0xF0, 0x8A, 0x0F], 0x0400);
    cpu.step(&mut mem);
    cpu.step(&mut mem);
    assert_eq!(cpu.registers().a(), 0xFF);
}

#[test]
fn eora_immediate() {
    // LDA #$FF, EORA #$0F
    let (mut cpu, mut mem) = setup(&[0x86, 0xFF, 0x88, 0x0F], 0x0400);
    cpu.step(&mut mem);
    cpu.step(&mut mem);
    assert_eq!(cpu.registers().a(), 0xF0);
}

#[test]
fn nega() {
    // LDA #$01, NEGA
    let (mut cpu, mut mem) = setup(&[0x86, 0x01, 0x40], 0x0400);
    cpu.step(&mut mem);
    cpu.step(&mut mem);
    assert_eq!(cpu.registers().a(), 0xFF);
}

#[test]
fn coma() {
    // LDA #$55, COMA
    let (mut cpu, mut mem) = setup(&[0x86, 0x55, 0x43], 0x0400);
    cpu.step(&mut mem);
    cpu.step(&mut mem);
    assert_eq!(cpu.registers().a(), 0xAA);
}

#[test]
fn inca_deca() {
    // LDA #$7F, INCA (overflow), DECA (back to 7F)
    let (mut cpu, mut mem) = setup(&[0x86, 0x7F, 0x4C, 0x4A], 0x0400);
    cpu.step(&mut mem);
    cpu.step(&mut mem); // INCA
    assert_eq!(cpu.registers().a(), 0x80);
    assert!(cpu.registers().cc.overflow());
    cpu.step(&mut mem); // DECA
    assert_eq!(cpu.registers().a(), 0x7F);
}

#[test]
fn clra() {
    // LDA #$42, CLRA
    let (mut cpu, mut mem) = setup(&[0x86, 0x42, 0x4F], 0x0400);
    cpu.step(&mut mem);
    cpu.step(&mut mem);
    assert_eq!(cpu.registers().a(), 0x00);
    assert!(cpu.registers().cc.zero());
    assert!(!cpu.registers().cc.carry());
}

#[test]
fn lsla() {
    // LDA #$81, LSLA
    let (mut cpu, mut mem) = setup(&[0x86, 0x81, 0x48], 0x0400);
    cpu.step(&mut mem);
    cpu.step(&mut mem);
    assert_eq!(cpu.registers().a(), 0x02);
    assert!(cpu.registers().cc.carry()); // bit 7 was set
}

#[test]
fn lsra() {
    // LDA #$03, LSRA
    let (mut cpu, mut mem) = setup(&[0x86, 0x03, 0x44], 0x0400);
    cpu.step(&mut mem);
    cpu.step(&mut mem);
    assert_eq!(cpu.registers().a(), 0x01);
    assert!(cpu.registers().cc.carry()); // bit 0 was set
}

// ---- Jump tests ----

#[test]
fn jmp_direct() {
    // JMP $1234
    let (mut cpu, mut mem) = setup(&[0x7E, 0x12, 0x34], 0x0400);
    cpu.step(&mut mem);
    assert_eq!(cpu.registers().pc, 0x1234);
}

#[test]
fn jmp_indexed() {
    // JMP [$0010]
    // Place target address 0x5678 at $0010
    let (mut cpu, mut mem) = setup(&[0x6E, 0x9F, 0x00, 0x10], 0x0400);
    mem.mem[0x0010] = 0x56;
    mem.mem[0x0011] = 0x78;
    cpu.step(&mut mem);
    println!("{:?}", cpu);
    assert_eq!(cpu.registers().pc, 0x5678);
}

// ---- Branch tests ----

#[test]
fn bra_always() {
    // BRA +2 (skip next 2 bytes)
    let (mut cpu, mut mem) = setup(&[0x20, 0x02, 0x12, 0x12, 0x12], 0x0400);
    cpu.step(&mut mem);
    assert_eq!(cpu.registers().pc, 0x0404); // 0x0402 + 2
}

#[test]
fn beq_taken() {
    // LDA #$00, BEQ +2
    let (mut cpu, mut mem) = setup(&[0x86, 0x00, 0x27, 0x02, 0x12, 0x12, 0x12], 0x0400);
    cpu.step(&mut mem); // LDA #0 → Z set
    cpu.step(&mut mem); // BEQ +2
    assert_eq!(cpu.registers().pc, 0x0406);
}

#[test]
fn beq_not_taken() {
    // LDA #$01, BEQ +2
    let (mut cpu, mut mem) = setup(&[0x86, 0x01, 0x27, 0x02, 0x12], 0x0400);
    cpu.step(&mut mem); // LDA #1 → Z clear
    cpu.step(&mut mem); // BEQ +2 (not taken)
    assert_eq!(cpu.registers().pc, 0x0404); // fell through
}

#[test]
fn bne_taken() {
    // LDA #$01, BNE +2
    let (mut cpu, mut mem) = setup(&[0x86, 0x01, 0x26, 0x02, 0x12, 0x12, 0x12], 0x0400);
    cpu.step(&mut mem);
    cpu.step(&mut mem);
    assert_eq!(cpu.registers().pc, 0x0406);
}

#[test]
fn bra_backward() {
    // At 0x0402: BRA -2 → 0x0402 (infinite loop)
    let (mut cpu, mut mem) = setup(&[0x12, 0x12, 0x20, 0xFE], 0x0400);
    cpu.step(&mut mem); // NOP → PC=0x0401
    cpu.step(&mut mem); // NOP → PC=0x0402
    cpu.step(&mut mem); // BRA -2 → PC=0x0402
    assert_eq!(cpu.registers().pc, 0x0402);
}

// ---- Subroutine tests ----

#[test]
fn bsr_rts() {
    // BSR +2, NOP, NOP, RTS (at +4)
    // Program: BSR to 0x0404, the subroutine does RTS
    let (mut cpu, mut mem) = setup(
        &[
            0x8D, 0x02, // BSR +2 → subroutine at 0x0404
            0x12, // NOP (return point)
            0x12, // NOP
            0x39, // RTS
        ],
        0x0400,
    );
    // Set up S register
    cpu.registers_mut().s = 0x8000;
    cpu.step(&mut mem); // BSR
    assert_eq!(cpu.registers().pc, 0x0404);
    cpu.step(&mut mem); // RTS
    assert_eq!(cpu.registers().pc, 0x0402); // returned to instruction after BSR
}

#[test]
fn jsr_extended_rts() {
    let (mut cpu, mut mem) = setup(
        &[
            0xBD, 0x04, 0x10, // JSR $0410
        ],
        0x0400,
    );
    // Place RTS at 0x0410
    mem.mem[0x0410] = 0x39;
    cpu.registers_mut().s = 0x8000;
    cpu.step(&mut mem); // JSR
    assert_eq!(cpu.registers().pc, 0x0410);
    cpu.step(&mut mem); // RTS
    assert_eq!(cpu.registers().pc, 0x0403);
}

// ---- Stack tests ----

#[test]
fn pshs_writes_word_low_byte_first() {
    let (mut cpu, mut mem) = setup(&[0x34, 0x10], 0x0400); // PSHS X
    cpu.registers_mut().s = 0x1000;
    cpu.registers_mut().x = 0x1234;

    assert_eq!(cpu.step(&mut mem), 7);
    assert_eq!(mem.writes, [(0x0FFF, 0x34), (0x0FFE, 0x12)]);
    assert_eq!(cpu.registers().s, 0x0FFE);
}

#[test]
fn pshu_writes_word_low_byte_first_across_address_wrap() {
    let (mut cpu, mut mem) = setup(&[0x36, 0x10], 0x0400); // PSHU X
    cpu.registers_mut().u = 0x0001;
    cpu.registers_mut().x = 0x1234;

    assert_eq!(cpu.step(&mut mem), 7);
    assert_eq!(mem.writes, [(0x0000, 0x34), (0xFFFF, 0x12)]);
    assert_eq!(cpu.registers().u, 0xFFFF);
}

#[test]
fn pshs_puls_a() {
    // LDA #$42, PSHS A, LDA #$00, PULS A
    let (mut cpu, mut mem) = setup(
        &[
            0x86, 0x42, // LDA #$42
            0x34, 0x02, // PSHS A
            0x86, 0x00, // LDA #$00
            0x35, 0x02, // PULS A
        ],
        0x0400,
    );
    cpu.registers_mut().s = 0x8000;
    cpu.step(&mut mem); // LDA #$42
    cpu.step(&mut mem); // PSHS A
    assert_eq!(cpu.registers().s, 0x7FFF);
    cpu.step(&mut mem); // LDA #$00
    assert_eq!(cpu.registers().a(), 0x00);
    cpu.step(&mut mem); // PULS A
    assert_eq!(cpu.registers().a(), 0x42);
    assert_eq!(cpu.registers().s, 0x8000);
}

#[test]
fn pshs_puls_multiple() {
    // PSHS A,B,X then PULS A,B,X
    let (mut cpu, mut mem) = setup(
        &[
            0x34, 0x16, // PSHS A,B,X  (bits: 0x02 A + 0x04 B + 0x10 X)
            0x35, 0x16, // PULS A,B,X
        ],
        0x0400,
    );
    cpu.registers_mut().s = 0x8000;
    cpu.registers_mut().set_a(0xAA);
    cpu.registers_mut().set_b(0xBB);
    cpu.registers_mut().x = 0x1234;
    cpu.step(&mut mem); // PSHS
    assert_eq!(cpu.registers().s, 0x7FFC); // 4 bytes pushed (A=1, B=1, X=2)
    // Clobber registers
    cpu.registers_mut().set_a(0x00);
    cpu.registers_mut().set_b(0x00);
    cpu.registers_mut().x = 0x0000;
    cpu.step(&mut mem); // PULS
    assert_eq!(cpu.registers().a(), 0xAA);
    assert_eq!(cpu.registers().b(), 0xBB);
    assert_eq!(cpu.registers().x, 0x1234);
    assert_eq!(cpu.registers().s, 0x8000);
}

// ---- Transfer / Exchange ----

#[test]
fn tfr_a_to_b() {
    // LDA #$42, TFR A,B
    let (mut cpu, mut mem) = setup(
        &[
            0x86, 0x42, // LDA #$42
            0x1F, 0x89, // TFR A,B
        ],
        0x0400,
    );
    cpu.step(&mut mem);
    cpu.step(&mut mem);
    assert_eq!(cpu.registers().b(), 0x42);
    assert_eq!(cpu.registers().a(), 0x42); // A unchanged
}

#[test]
fn exg_a_b() {
    let (mut cpu, mut mem) = setup(
        &[
            0x86, 0xAA, // LDA #$AA
            0xC6, 0x55, // LDB #$55
            0x1E, 0x89, // EXG A,B
        ],
        0x0400,
    );
    cpu.step(&mut mem);
    cpu.step(&mut mem);
    cpu.step(&mut mem);
    assert_eq!(cpu.registers().a(), 0x55);
    assert_eq!(cpu.registers().b(), 0xAA);
}

#[test]
fn tfr_d_to_x() {
    // LDD #$1234, TFR D,X
    let (mut cpu, mut mem) = setup(
        &[
            0xCC, 0x12, 0x34, // LDD #$1234
            0x1F, 0x01, // TFR D,X
        ],
        0x0400,
    );
    cpu.step(&mut mem);
    cpu.step(&mut mem);
    assert_eq!(cpu.registers().x, 0x1234);
}

// ---- MUL ----

#[test]
fn mul_instruction() {
    // LDA #10, LDB #20, MUL → D = 200
    let (mut cpu, mut mem) = setup(
        &[
            0x86, 0x0A, // LDA #10
            0xC6, 0x14, // LDB #20
            0x3D, // MUL
        ],
        0x0400,
    );
    cpu.step(&mut mem);
    cpu.step(&mut mem);
    cpu.step(&mut mem);
    assert_eq!(cpu.registers().d, 200);
}

// ---- ABX ----

#[test]
fn abx_instruction() {
    // LDX #$1000, LDB #$42, ABX → X = $1042
    let (mut cpu, mut mem) = setup(
        &[
            0x8E, 0x10, 0x00, // LDX #$1000
            0xC6, 0x42, // LDB #$42
            0x3A, // ABX
        ],
        0x0400,
    );
    cpu.step(&mut mem);
    cpu.step(&mut mem);
    cpu.step(&mut mem);
    assert_eq!(cpu.registers().x, 0x1042);
}

// ---- SEX ----

#[test]
fn sex_instruction() {
    // LDB #$80, SEX → D = $FF80
    let (mut cpu, mut mem) = setup(
        &[
            0xC6, 0x80, // LDB #$80
            0x1D, // SEX
        ],
        0x0400,
    );
    cpu.step(&mut mem);
    cpu.step(&mut mem);
    assert_eq!(cpu.registers().d, 0xFF80);
    assert!(cpu.registers().cc.negative());
}

// ---- ORCC / ANDCC ----

#[test]
fn orcc_andcc() {
    let (mut cpu, mut mem) = setup(
        &[
            0x1A, 0xFF, // ORCC #$FF  → all flags set
            0x1C, 0x00, // ANDCC #$00 → all flags clear
        ],
        0x0400,
    );
    cpu.step(&mut mem);
    assert_eq!(cpu.registers().cc.to_byte(), 0xFF);
    cpu.step(&mut mem);
    assert_eq!(cpu.registers().cc.to_byte(), 0x00);
}

// ---- SUBD immediate ----

#[test]
fn subd_immediate() {
    // LDD #$1000, SUBD #$0001
    let (mut cpu, mut mem) = setup(
        &[
            0xCC, 0x10, 0x00, // LDD #$1000
            0x83, 0x00, 0x01, // SUBD #$0001
        ],
        0x0400,
    );
    cpu.step(&mut mem);
    cpu.step(&mut mem);
    assert_eq!(cpu.registers().d, 0x0FFF);
}

// ---- ADDD immediate ----

#[test]
fn addd_immediate() {
    // LDD #$1000, ADDD #$0234
    let (mut cpu, mut mem) = setup(
        &[
            0xCC, 0x10, 0x00, // LDD #$1000
            0xC3, 0x02, 0x34, // ADDD #$0234
        ],
        0x0400,
    );
    cpu.step(&mut mem);
    cpu.step(&mut mem);
    assert_eq!(cpu.registers().d, 0x1234);
}

// ---- Indexed addressing basic ----

#[test]
fn lda_indexed_zero_offset() {
    // LDX #$0500, write $42 at $0500, LDA ,X
    let (mut cpu, mut mem) = setup(
        &[
            0x8E, 0x05, 0x00, // LDX #$0500
            0xA6, 0x84, // LDA ,X (zero offset, non-indirect)
        ],
        0x0400,
    );
    mem.mem[0x0500] = 0x42;
    cpu.step(&mut mem);
    cpu.step(&mut mem);
    assert_eq!(cpu.registers().a(), 0x42);
}

#[test]
fn lda_indexed_5bit_offset() {
    // LDX #$0500, LDA 3,X (post-byte: 0b0_00_00011 = 0x03)
    let (mut cpu, mut mem) = setup(
        &[
            0x8E, 0x05, 0x00, // LDX #$0500
            0xA6, 0x03, // LDA 3,X
        ],
        0x0400,
    );
    mem.mem[0x0503] = 0x99;
    cpu.step(&mut mem);
    cpu.step(&mut mem);
    assert_eq!(cpu.registers().a(), 0x99);
}

#[test]
fn lda_indexed_postinc2() {
    // LDX #$0500, LDA ,X++ (post-byte: 0x81)
    let (mut cpu, mut mem) = setup(
        &[
            0x8E, 0x05, 0x00, // LDX #$0500
            0xA6, 0x81, // LDA ,X++
        ],
        0x0400,
    );
    mem.mem[0x0500] = 0xAB;
    cpu.step(&mut mem);
    cpu.step(&mut mem);
    assert_eq!(cpu.registers().a(), 0xAB);
    assert_eq!(cpu.registers().x, 0x0502);
}

#[test]
fn lda_indexed_predec2() {
    // LDX #$0502, LDA ,--X (post-byte: 0x83)
    let (mut cpu, mut mem) = setup(
        &[
            0x8E, 0x05, 0x02, // LDX #$0502
            0xA6, 0x83, // LDA ,--X
        ],
        0x0400,
    );
    mem.mem[0x0500] = 0xCD;
    cpu.step(&mut mem);
    cpu.step(&mut mem);
    assert_eq!(cpu.registers().a(), 0xCD);
    assert_eq!(cpu.registers().x, 0x0500);
}

// ---- LEAX ----

#[test]
fn leax_indexed() {
    // LDX #$1000, LEAX 5,X → X = $1005
    let (mut cpu, mut mem) = setup(
        &[
            0x8E, 0x10, 0x00, // LDX #$1000
            0x30, 0x05, // LEAX 5,X (5-bit offset = 5)
        ],
        0x0400,
    );
    cpu.step(&mut mem);
    cpu.step(&mut mem);
    assert_eq!(cpu.registers().x, 0x1005);
    assert!(!cpu.registers().cc.zero());
}

// ---- SWI ----

#[test]
fn swi_instruction() {
    let (mut cpu, mut mem) = setup(
        &[0x3F], // SWI
        0x0400,
    );
    cpu.registers_mut().s = 0x8000;
    // Set SWI vector
    mem.mem[0xFFFA] = 0x10;
    mem.mem[0xFFFB] = 0x00;

    cpu.step(&mut mem);
    assert_eq!(cpu.registers().pc, 0x1000);
    assert!(cpu.registers().cc.irq_inhibit());
    assert!(cpu.registers().cc.firq_inhibit());
    assert!(cpu.registers().cc.entire());
    // S should have decremented by 12 bytes (entire state)
    assert_eq!(cpu.registers().s, 0x8000 - 12);
}

// ---- RTI (full from NMI) ----

#[test]
fn rti_full() {
    // Simulate: push entire state (E=1) and PC, then RTI
    let mut mem = TestMem::new();
    mem.set_reset_vector(0x0400);
    mem.mem[0x0400] = 0x3B; // RTI

    let mut cpu = Cpu::new();
    cpu.reset(&mut mem);
    cpu.registers_mut().s = 0x8000;

    // Manually push entire state (NMI style: CC, A, B, DP, X, Y, U, PC)
    let return_pc: u16 = 0x1234;
    let cc_byte: u8 = CC_E; // E=1 for full state
    cpu.registers_mut().s -= 1;
    mem.mem[cpu.registers().s as usize] = (return_pc & 0xFF) as u8; // PC lo
    cpu.registers_mut().s -= 1;
    mem.mem[cpu.registers().s as usize] = (return_pc >> 8) as u8; // PC hi
    cpu.registers_mut().s -= 9; // A, B, DP, X, Y, U; Skip 9 bytes (1+1+1+2+2+2) for remaining registers
    cpu.registers_mut().s -= 1;
    mem.mem[cpu.registers().s as usize] = cc_byte; // CC

    cpu.step(&mut mem); // RTI
    assert_eq!(cpu.registers().pc, 0x1234);
    assert!(cpu.registers().cc.entire());
}

// ---- RTI (short from FIRQ) ----

#[test]
fn rti_short() {
    // Simulate: push CC (E=0) and PC, then RTI
    let mut mem = TestMem::new();
    mem.set_reset_vector(0x0400);
    mem.mem[0x0400] = 0x3B; // RTI

    let mut cpu = Cpu::new();
    cpu.reset(&mut mem);
    cpu.registers_mut().s = 0x8000;

    // Manually push a short frame (FIRQ style: CC, PC)
    let return_pc: u16 = 0x1234;
    let cc_byte: u8 = 0x00; // E=0
    cpu.registers_mut().s -= 1;
    mem.mem[cpu.registers().s as usize] = (return_pc & 0xFF) as u8; // PC lo
    cpu.registers_mut().s -= 1;
    mem.mem[cpu.registers().s as usize] = (return_pc >> 8) as u8; // PC hi
    cpu.registers_mut().s -= 1;
    mem.mem[cpu.registers().s as usize] = cc_byte; // CC

    cpu.step(&mut mem); // RTI
    assert_eq!(cpu.registers().pc, 0x1234);
    assert!(!cpu.registers().cc.entire());
}

// ---- Page 1 long branch ----

#[test]
fn lbeq_taken() {
    // LDA #0, LBEQ +$0100
    // After fetching the 4-byte LBEQ instruction (at 0x0402..0x0405),
    // PC = 0x0406. The 16-bit offset 0x0100 is added to that.
    let (mut cpu, mut mem) = setup(
        &[
            0x86, 0x00, // LDA #$00
            0x10, 0x27, 0x01, 0x00, // LBEQ +$0100
        ],
        0x0400,
    );
    cpu.step(&mut mem); // LDA → Z set
    cpu.step(&mut mem); // LBEQ
    assert_eq!(cpu.registers().pc, 0x0406 + 0x0100);
}

#[test]
fn lbeq_not_taken() {
    let (mut cpu, mut mem) = setup(
        &[
            0x86, 0x01, // LDA #$01
            0x10, 0x27, 0x01, 0x00, // LBEQ +$0100
        ],
        0x0400,
    );
    cpu.step(&mut mem);
    cpu.step(&mut mem);
    assert_eq!(cpu.registers().pc, 0x0406); // fell through
}

// ---- Page 1 LDY ----

#[test]
fn ldy_immediate() {
    let (mut cpu, mut mem) = setup(
        &[0x10, 0x8E, 0xBE, 0xEF], // LDY #$BEEF
        0x0400,
    );
    cpu.step(&mut mem);
    assert_eq!(cpu.registers().y, 0xBEEF);
}

// ---- Page 1 LDS ----

#[test]
fn lds_immediate() {
    let (mut cpu, mut mem) = setup(
        &[0x10, 0xCE, 0x80, 0x00], // LDS #$8000
        0x0400,
    );
    cpu.step(&mut mem);
    assert_eq!(cpu.registers().s, 0x8000);
}

// ---- Page 1 Immediate A/D/X ----

#[test]
fn cmpa_immediate() {
    let (mut cpu, mut mem) = setup(
        &[
            0x86, 0x42, // LDA #$42
            0x81, 0x42, // CMPA #$42
        ],
        0x0400,
    );
    cpu.step(&mut mem);
    cpu.step(&mut mem);
    assert!(cpu.registers().cc.zero());
}

// ---- Page 1 Extended A/D/X ----

#[test]
fn cmpa_extended() {
    let (mut cpu, mut mem) = setup(
        &[
            0x86, 0x42, // LDA #$42
            0xB1, 0x04, 0x10, // CMPA $0410
        ],
        0x0400,
    );
    mem.mem[0x0410] = 0x42;
    cpu.step(&mut mem);
    cpu.step(&mut mem);
    assert!(cpu.registers().cc.zero());
}

// ---- Page 2 CMPU ----

#[test]
fn cmpu_immediate() {
    let (mut cpu, mut mem) = setup(
        &[
            0xCE, 0x10, 0x00, // LDU #$1000
            0x11, 0x83, 0x10, 0x00, // CMPU #$1000
        ],
        0x0400,
    );
    cpu.step(&mut mem);
    cpu.step(&mut mem);
    assert!(cpu.registers().cc.zero());
}

// ---- Counting loop integration test ----

#[test]
fn counting_loop() {
    // Count from 0 to 10 in register B using a loop:
    //   CLRB          ; B = 0
    // loop:
    //   INCB          ; B++
    //   CMPB #10
    //   BNE loop
    //   SWI           ; halt (we'll use it as a stop marker)
    let program: &[u8] = &[
        0x5F, // CLRB
        0x5C, // INCB
        0xC1, 0x0A, // CMPB #10
        0x26, 0xFB, // BNE -5 (back to INCB)
        0x3F, // SWI
    ];

    let (mut cpu, mut mem) = setup(program, 0x0400);
    cpu.registers_mut().s = 0x8000;
    // Set SWI vector to a known address so execution doesn't fly off
    mem.mem[0xFFFA] = 0xFF;
    mem.mem[0xFFFB] = 0x00;

    // Run until SWI is hit (PC jumps to $FF00)
    for _ in 0..200 {
        cpu.step(&mut mem);
        if cpu.registers().pc == 0xFF00 {
            break;
        }
    }
    assert_eq!(cpu.registers().b(), 10);
    assert_eq!(cpu.registers().pc, 0xFF00); // SWI vector
}

// ---- Direct page tests ----

#[test]
fn direct_page_register() {
    // Set DP=$10 via TFR, then LDA <$20 reads from $1020
    let (mut cpu, mut mem) = setup(
        &[
            0x86, 0x10, // LDA #$10
            0x1F, 0x8B, // TFR A,DP
            0x96, 0x20, // LDA <$20 (direct page: DP:$20 = $1020)
        ],
        0x0400,
    );
    mem.mem[0x1020] = 0x77;
    cpu.step(&mut mem); // LDA #$10
    cpu.step(&mut mem); // TFR A,DP
    assert_eq!(cpu.registers().dp, 0x10);
    cpu.step(&mut mem); // LDA <$20
    assert_eq!(cpu.registers().a(), 0x77);
}

// ---- Extended addressing ----

#[test]
fn lda_extended() {
    let (mut cpu, mut mem) = setup(
        &[0xB6, 0x12, 0x34], // LDA $1234
        0x0400,
    );
    mem.mem[0x1234] = 0xEE;
    cpu.step(&mut mem);
    assert_eq!(cpu.registers().a(), 0xEE);
}

// ---- CMPX ----

#[test]
fn cmpx_immediate() {
    let (mut cpu, mut mem) = setup(
        &[
            0x8E, 0x10, 0x00, // LDX #$1000
            0x8C, 0x10, 0x00, // CMPX #$1000
        ],
        0x0400,
    );
    cpu.step(&mut mem);
    cpu.step(&mut mem);
    assert!(cpu.registers().cc.zero());
    assert_eq!(cpu.registers().x, 0x1000); // unchanged
}

// ---- Memory read-modify-write (INC direct) ----

#[test]
fn inc_direct() {
    let (mut cpu, mut mem) = setup(
        &[0x0C, 0x50], // INC <$50
        0x0400,
    );
    mem.mem[0x0050] = 0x41;
    cpu.step(&mut mem);
    assert_eq!(mem.mem[0x0050], 0x42);
}

// ===========================================================================
// Undocumented opcodes
// ===========================================================================

// ---- XHCF: Halt and Catch Fire (0x14, 0x15, 0xCD) ----

#[test]
fn xhcf_0x14_halts_cpu() {
    let (mut cpu, mut mem) = setup(&[0x14], 0x0400);
    assert!(!cpu.halted());
    cpu.step(&mut mem);
    assert!(cpu.halted());
}

#[test]
fn xhcf_0xcd_halts_cpu() {
    let (mut cpu, mut mem) = setup(&[0xCD], 0x0400);
    assert!(!cpu.halted());
    cpu.step(&mut mem);
    assert!(cpu.halted());
}

#[test]
fn illegal_opcode_sets_flag_but_execution_continues() {
    let (mut cpu, mut mem) = setup(&[0x87, 0x12], 0x0400);

    let first_cycles = cpu.step(&mut mem);
    assert_eq!(first_cycles, 1);
    assert!(cpu.illegal());
    assert!(!cpu.halted());
    assert_eq!(cpu.registers().pc, 0x0401);

    let second_cycles = cpu.step(&mut mem);
    assert_eq!(second_cycles, 2);
    assert_eq!(cpu.registers().pc, 0x0402);
    assert!(!cpu.halted());
}

// ---- X18: undocumented flag rotate (0x18) ----

#[test]
fn x18_flag_transform() {
    // ORCC #$FF then X18. After fetch of 0x18 PC = 0x0403; post-byte is 0xFF.
    // With CC=0xFF and post=0xFF: post_cc=0xFF
    //   E' = post_cc & CC_F(0x40) != 0 → true
    //   F' = post_cc & CC_H(0x20) != 0 → true
    //   H' = post_cc & CC_I(0x10) != 0 → true
    //   I' = post_cc & CC_N(0x08) != 0 → true
    //   N' = post_cc & CC_Z(0x04) != 0 → true
    //   Z' = post_cc & CC_V(0x02) != 0 → true
    //   V' = (post_cc & CC_C(0x01)) | (post_cc & CC_Z(0x04)) != 0 → true
    //   C' = false
    // Result CC = 0xFE (all set except C).
    let (mut cpu, mut mem) = setup(
        &[
            0x1A, 0xFF, // ORCC #$FF → CC = 0xFF
            0x18, // X18 (1-byte; reads post from PC+1 = 0x0403)
            0xFF, // post byte
        ],
        0x0400,
    );
    cpu.step(&mut mem); // ORCC
    assert_eq!(cpu.registers().cc.to_byte(), 0xFF);
    cpu.step(&mut mem); // X18
    assert_eq!(cpu.registers().cc.to_byte(), 0xFE); // C cleared, all others set
    assert_eq!(cpu.registers().pc, 0x0403); // PC advanced past 0x18 only
}

// ---- XANDCC immediate (0x38) ----

#[test]
fn xandcc_undoc_0x38() {
    // Clears all flags like ANDCC; uses the undocumented opcode 0x38.
    let (mut cpu, mut mem) = setup(
        &[
            0x1A, 0xFF, // ORCC #$FF → all flags set
            0x38, 0x00, // XANDCC #$00 → all flags cleared
        ],
        0x0400,
    );
    cpu.step(&mut mem);
    assert_eq!(cpu.registers().cc.to_byte(), 0xFF);
    cpu.step(&mut mem);
    assert_eq!(cpu.registers().cc.to_byte(), 0x00);
}

// ---- RESET undocumented (0x3E) ----

#[test]
fn reset_undoc_0x3e_jumps_and_preserves_fi() {
    // ANDCC #$AF clears F(0x40) and I(0x10) bits. Then RESET (0x3E) should
    // NOT set them (unlike software RESET would).
    let (mut cpu, mut mem) = setup(
        &[
            0x1C, 0xAF, // ANDCC #$AF → clear F and I
            0x3E, // RESET undoc
        ],
        0x0400,
    );
    cpu.registers_mut().s = 0x8000;
    mem.mem[0xFFFE] = 0x10;
    mem.mem[0xFFFF] = 0x00; // RESET vector → 0x1000
    cpu.step(&mut mem); // ANDCC
    assert!(!cpu.registers().cc.firq_inhibit());
    assert!(!cpu.registers().cc.irq_inhibit());
    cpu.step(&mut mem); // RESET undoc
    assert_eq!(cpu.registers().pc, 0x1000);
    assert!(!cpu.registers().cc.firq_inhibit()); // F not set by instruction
    assert!(!cpu.registers().cc.irq_inhibit()); // I not set by instruction
    assert_eq!(cpu.registers().s, 0x8000 - 12); // full 12-byte frame pushed
    let saved_cc = mem.mem[cpu.registers().s as usize];
    assert_eq!(saved_cc & 0x80, 0x00); // E was NOT set before push
}

// ---- XCLRA: CLR A but C unchanged (0x4E) ----

#[test]
fn xclra_undoc_zeroes_a_leaves_carry() {
    let (mut cpu, mut mem) = setup(
        &[
            0x86, 0xFF, // LDA #$FF
            0x1A, 0x01, // ORCC #$01 → set C
            0x4E, // XCLRA
        ],
        0x0400,
    );
    cpu.step(&mut mem); // LDA #$FF
    cpu.step(&mut mem); // ORCC — set C
    cpu.step(&mut mem); // XCLRA
    assert_eq!(cpu.registers().a(), 0x00);
    assert!(cpu.registers().cc.zero());
    assert!(!cpu.registers().cc.negative());
    assert!(!cpu.registers().cc.overflow());
    assert!(cpu.registers().cc.carry()); // C must remain set
}

// ---- XCLRB: CLR B but C unchanged (0x5E) ----

#[test]
fn xclrb_undoc_zeroes_b_leaves_carry() {
    let (mut cpu, mut mem) = setup(
        &[
            0xC6, 0xAA, // LDB #$AA
            0x1A, 0x01, // ORCC — set C
            0x5E, // XCLRB
        ],
        0x0400,
    );
    cpu.step(&mut mem); // LDB
    cpu.step(&mut mem); // ORCC
    cpu.step(&mut mem); // XCLRB
    assert_eq!(cpu.registers().b(), 0x00);
    assert!(cpu.registers().cc.zero());
    assert!(!cpu.registers().cc.negative());
    assert!(!cpu.registers().cc.overflow());
    assert!(cpu.registers().cc.carry()); // C unchanged
}

// ---- TFR / EXG mixed-size undocumented behaviour ----

#[test]
fn tfr_mixed_size_gives_0xff() {
    // TFR B (8-bit, code=9) → X (16-bit, code=1): post-byte = 0x91
    // Because sizes differ, X receives 0xFFFF (undocumented result).
    let (mut cpu, mut mem) = setup(
        &[
            0xC6, 0x42, // LDB #$42
            0x1F, 0x91, // TFR B,X
        ],
        0x0400,
    );
    cpu.step(&mut mem); // LDB
    cpu.step(&mut mem); // TFR B,X
    assert_eq!(cpu.registers().x, 0xFFFF);
    assert_eq!(cpu.registers().b(), 0x42); // source unchanged
}

#[test]
fn tfr_mixed_size_16_to_8_gives_ff() {
    // TFR X (16-bit, code=1) → A (8-bit, code=8): post-byte = 0x18
    // A receives 0xFF.
    let (mut cpu, mut mem) = setup(
        &[
            0x8E, 0x12, 0x34, // LDX #$1234
            0x1F, 0x18, // TFR X,A
        ],
        0x0400,
    );
    cpu.step(&mut mem); // LDX
    cpu.step(&mut mem); // TFR X,A
    assert_eq!(cpu.registers().a(), 0xFF);
    assert_eq!(cpu.registers().x, 0x1234); // source unchanged
}

#[test]
fn exg_mixed_size_both_get_ff() {
    // EXG A (8-bit, code=8) ↔ X (16-bit, code=1): post-byte = 0x81
    // Both A and X receive 0xFF / 0xFFFF respectively.
    let (mut cpu, mut mem) = setup(
        &[
            0x86, 0x55, // LDA #$55
            0x8E, 0x12, 0x34, // LDX #$1234
            0x1E, 0x81, // EXG A,X
        ],
        0x0400,
    );
    cpu.step(&mut mem); // LDA
    cpu.step(&mut mem); // LDX
    cpu.step(&mut mem); // EXG A,X
    assert_eq!(cpu.registers().a(), 0xFF);
    assert_eq!(cpu.registers().x, 0xFFFF);
}

// ---- Undocumented SWI2 (0x10 0x3E): does not set E before pushing ----

#[test]
fn swi2_undoc_page1_no_e_flag_in_frame() {
    let (mut cpu, mut mem) = setup(
        &[
            0x1C, 0x7F, // ANDCC #$7F → clear E
            0x10, 0x3E, // SWI2 undocumented
        ],
        0x0400,
    );
    cpu.registers_mut().s = 0x8000;
    mem.mem[0xFFF4] = 0x20;
    mem.mem[0xFFF5] = 0x00; // SWI2 vector → 0x2000
    cpu.step(&mut mem); // ANDCC — E clear
    cpu.step(&mut mem); // SWI2 undoc
    assert_eq!(cpu.registers().pc, 0x2000);
    assert_eq!(cpu.registers().s, 0x8000 - 12);
    let saved_cc = mem.mem[cpu.registers().s as usize];
    assert_eq!(saved_cc & 0x80, 0x00); // E was NOT set before push
}

// ---- XFIRQ (0x11 0x3E): push state, jump via FIRQ vector, no flag changes ----

#[test]
fn xfirq_undoc_jumps_via_firq_vector_no_flag_changes() {
    let (mut cpu, mut mem) = setup(
        &[
            0x1C, 0xAF, // ANDCC #$AF → clear F and I
            0x11, 0x3E, // XFIRQ
        ],
        0x0400,
    );
    cpu.registers_mut().s = 0x8000;
    mem.mem[0xFFF6] = 0x30;
    mem.mem[0xFFF7] = 0x00; // FIRQ vector → 0x3000
    cpu.step(&mut mem); // ANDCC
    assert!(!cpu.registers().cc.firq_inhibit());
    assert!(!cpu.registers().cc.irq_inhibit());
    cpu.step(&mut mem); // XFIRQ
    assert_eq!(cpu.registers().pc, 0x3000);
    assert!(!cpu.registers().cc.firq_inhibit()); // F still clear
    assert!(!cpu.registers().cc.irq_inhibit()); // I still clear
    assert_eq!(cpu.registers().s, 0x8000 - 12); // full state pushed
}

// ---- XNC: NEG if C=0, COM if C=1 ----

#[test]
fn xnc_a_carry_clear_acts_as_nega() {
    // 0x42: XNC A — C=0 → behaves like NEGA
    let (mut cpu, mut mem) = setup(
        &[
            0x86, 0x05, // LDA #$05
            0x1C, 0xFE, // ANDCC #$FE → clear C
            0x42, // XNC A
        ],
        0x0400,
    );
    cpu.step(&mut mem);
    cpu.step(&mut mem);
    cpu.step(&mut mem);
    assert_eq!(cpu.registers().a(), 0xFB); // neg(0x05) = 0xFB (two's complement)
    assert!(cpu.registers().cc.carry()); // neg of non-zero sets C
}

#[test]
fn xnc_a_carry_set_acts_as_coma() {
    // 0x42: XNC A — C=1 → behaves like COMA
    let (mut cpu, mut mem) = setup(
        &[
            0x86, 0xAA, // LDA #$AA
            0x1A, 0x01, // ORCC #$01 → set C
            0x42, // XNC A
        ],
        0x0400,
    );
    cpu.step(&mut mem);
    cpu.step(&mut mem);
    cpu.step(&mut mem);
    assert_eq!(cpu.registers().a(), 0x55); // ~$AA = $55
    assert!(cpu.registers().cc.carry()); // COM always sets C
}

#[test]
fn xnc_b_carry_clear_acts_as_negb() {
    // 0x52: XNC B — C=0 → behaves like NEGB
    let (mut cpu, mut mem) = setup(
        &[
            0xC6, 0x01, // LDB #$01
            0x1C, 0xFE, // ANDCC #$FE → clear C
            0x52, // XNC B
        ],
        0x0400,
    );
    cpu.step(&mut mem);
    cpu.step(&mut mem);
    cpu.step(&mut mem);
    assert_eq!(cpu.registers().b(), 0xFF);
}

#[test]
fn xnc_direct_carry_set_acts_as_com() {
    // 0x02: XNC direct — C=1 → behaves like COM
    let (mut cpu, mut mem) = setup(
        &[
            0x1A, 0x01, // ORCC #$01 → set C
            0x02, 0x50, // XNC <$50
        ],
        0x0400,
    );
    mem.mem[0x0050] = 0x0F;
    cpu.step(&mut mem);
    cpu.step(&mut mem);
    assert_eq!(mem.mem[0x0050], 0xF0); // ~0x0F = 0xF0
}

// ---- XDEC: DEC but C reflects (original != 0) ----

#[test]
fn xdec_a_nonzero_sets_carry() {
    // 0x4B: XDEC A — operand=3 → result=2, C=1 (3 != 0)
    let (mut cpu, mut mem) = setup(
        &[
            0x86, 0x03, // LDA #$03
            0x1C, 0xFE, // ANDCC #$FE → clear C
            0x4B, // XDEC A
        ],
        0x0400,
    );
    cpu.step(&mut mem);
    cpu.step(&mut mem);
    cpu.step(&mut mem);
    assert_eq!(cpu.registers().a(), 0x02);
    assert!(cpu.registers().cc.carry()); // 3 != 0 → C set
}

#[test]
fn xdec_a_zero_clears_carry() {
    // 0x4B: XDEC A — operand=0 → result=0xFF, C=0 (0 == 0)
    let (mut cpu, mut mem) = setup(
        &[
            0x86, 0x00, // LDA #$00
            0x1A, 0x01, // ORCC #$01 → set C (to verify it gets cleared)
            0x4B, // XDEC A
        ],
        0x0400,
    );
    cpu.step(&mut mem);
    cpu.step(&mut mem);
    cpu.step(&mut mem);
    assert_eq!(cpu.registers().a(), 0xFF);
    assert!(!cpu.registers().cc.carry()); // 0 == 0 → C cleared
    assert!(cpu.registers().cc.negative()); // 0xFF is negative
}

#[test]
fn xdec_b_nonzero_sets_carry() {
    // 0x5B: XDEC B — operand=0x80 → result=0x7F, V set, C set (0x80 != 0)
    let (mut cpu, mut mem) = setup(
        &[
            0xC6, 0x80, // LDB #$80
            0x1C, 0xFE, // ANDCC #$FE → clear C
            0x5B, // XDEC B
        ],
        0x0400,
    );
    cpu.step(&mut mem);
    cpu.step(&mut mem);
    cpu.step(&mut mem);
    assert_eq!(cpu.registers().b(), 0x7F);
    assert!(cpu.registers().cc.overflow()); // 0x80 → V set (same as DEC)
    assert!(cpu.registers().cc.carry()); // 0x80 != 0 → C set
}

#[test]
fn xdec_direct_zero_clears_carry() {
    // 0x0B: XDEC direct — operand=0 → carry cleared
    let (mut cpu, mut mem) = setup(
        &[
            0x1A, 0x01, // ORCC #$01 → set C
            0x0B, 0x50, // XDEC <$50
        ],
        0x0400,
    );
    mem.mem[0x0050] = 0x00;
    cpu.step(&mut mem);
    cpu.step(&mut mem);
    assert_eq!(mem.mem[0x0050], 0xFF);
    assert!(!cpu.registers().cc.carry()); // 0 == 0 → C cleared
}

// ---- XADDD (page 1, 0x10 0xC3 / 0xD3): sets flags like ADDD, result discarded ----

#[test]
fn xaddd_imm_sets_flags_discards_result() {
    // XADDD #$0001 with D=$FFFF should set C and Z (wraps to 0x0000).
    let (mut cpu, mut mem) = setup(
        &[
            0xCC, 0xFF, 0xFF, // LDD #$FFFF
            0x10, 0xC3, 0x00, 0x01, // XADDD #$0001
        ],
        0x0400,
    );
    cpu.step(&mut mem); // LDD
    cpu.step(&mut mem); // XADDD imm
    assert_eq!(cpu.registers().d, 0xFFFF); // D unchanged
    assert!(cpu.registers().cc.carry()); // overflow into carry
    assert!(cpu.registers().cc.zero()); // result would be 0
}

#[test]
fn xaddd_direct_sets_flags_discards_result() {
    // XADDD <$50 with D=$1000 and mem[$50]=$0234 → result 0x1234, no C/Z.
    let (mut cpu, mut mem) = setup(
        &[
            0xCC, 0x10, 0x00, // LDD #$1000
            0x10, 0xD3, 0x50, // XADDD <$50
        ],
        0x0400,
    );
    mem.mem[0x0050] = 0x02;
    mem.mem[0x0051] = 0x34;
    cpu.step(&mut mem); // LDD
    cpu.step(&mut mem); // XADDD direct
    assert_eq!(cpu.registers().d, 0x1000); // D unchanged
    assert!(!cpu.registers().cc.carry());
    assert!(!cpu.registers().cc.zero());
    assert!(!cpu.registers().cc.negative()); // 0x1234 is positive
}

// ---- XADDU (page 2, 0x11 0xC3 / 0xD3): adds (U | 0xFF00) with operand ----

#[test]
fn xaddu_imm_sets_flags_discards_result() {
    // U=$0000, so (U | 0xFF00) = 0xFF00. XADDU #$0100 → 0xFF00 + 0x0100 = 0x0000 + carry.
    let (mut cpu, mut mem) = setup(
        &[
            0xCE, 0x00, 0x00, // LDU #$0000
            0x11, 0xC3, 0x01, 0x00, // XADDU #$0100
        ],
        0x0400,
    );
    cpu.registers_mut().s = 0x8100; // arm NMI safely
    cpu.step(&mut mem); // LDU
    cpu.step(&mut mem); // XADDU imm
    assert_eq!(cpu.registers().u, 0x0000); // U unchanged
    assert!(cpu.registers().cc.carry()); // 0xFF00 + 0x0100 overflows
    assert!(cpu.registers().cc.zero()); // result is 0x0000
}

#[test]
fn xaddu_direct_sets_flags_discards_result() {
    // U=$00FF → (U | 0xFF00) = 0xFFFF. XADDU <$50 = $0001 → 0xFFFF + 0x0001 = 0x0000 + C.
    let (mut cpu, mut mem) = setup(
        &[
            0xCE, 0x00, 0xFF, // LDU #$00FF
            0x11, 0xD3, 0x50, // XADDU <$50
        ],
        0x0400,
    );
    cpu.registers_mut().s = 0x8100;
    mem.mem[0x0050] = 0x00;
    mem.mem[0x0051] = 0x01;
    cpu.step(&mut mem); // LDU
    cpu.step(&mut mem); // XADDU direct
    assert_eq!(cpu.registers().u, 0x00FF); // U unchanged
    assert!(cpu.registers().cc.carry());
    assert!(cpu.registers().cc.zero());
}

// ---- Interrupt line handling ----

/// Helper: set up a CPU with a stack, I/F bits cleared, and two vectors pointing
/// at simple RTI handlers.
fn setup_irq_test() -> (Cpu, TestMem) {
    let (mut cpu, mut mem) = setup(&[0x12], 0x0400); // NOP at program entry
    cpu.registers_mut().s = 0x0C00;
    // Clear I and F so interrupts are unmasked
    cpu.registers_mut().cc.set_irq_inhibit(false);
    cpu.registers_mut().cc.set_firq_inhibit(false);
    // IRQ vector → 0x0500, FIRQ vector → 0x0600
    mem.mem[0xFFF8] = 0x05;
    mem.mem[0xFFF9] = 0x00;
    mem.mem[0xFFF6] = 0x06;
    mem.mem[0xFFF7] = 0x00;
    // RTI at each handler address
    mem.mem[0x0500] = 0x3B; // RTI
    mem.mem[0x0600] = 0x3B; // RTI
    (cpu, mem)
}

#[test]
fn irq_line_stays_asserted_after_handler_entry() {
    // After the CPU takes an IRQ and enters the handler, the IRQ line must still
    // be held so that RTI (which restores I=0) re-triggers the interrupt if the
    // peripheral has not de-asserted in the meantime.
    let (mut cpu, mut mem) = setup_irq_test();

    cpu.set_irq(true);

    // Step 1: takes IRQ, jumps to handler
    cpu.step(&mut mem);
    assert_eq!(cpu.registers().pc, 0x0500, "should be in IRQ handler");
    assert!(
        cpu.registers().cc.irq_inhibit(),
        "I bit set by handler entry"
    );

    // Step 2: RTI — restores the saved CC (I=0), returns to 0x0400
    cpu.step(&mut mem);
    assert_eq!(cpu.registers().pc, 0x0400);
    assert!(!cpu.registers().cc.irq_inhibit(), "I bit restored by RTI");

    // Step 3: IRQ line still asserted by peripheral → fires again immediately
    cpu.step(&mut mem);
    assert_eq!(cpu.registers().pc, 0x0500, "IRQ should re-fire after RTI");
}

#[test]
fn firq_line_stays_asserted_after_handler_entry() {
    let (mut cpu, mut mem) = setup_irq_test();

    cpu.set_firq(true);

    cpu.step(&mut mem); // takes FIRQ
    assert_eq!(cpu.registers().pc, 0x0600, "should be in FIRQ handler");
    assert!(cpu.registers().cc.firq_inhibit());

    cpu.step(&mut mem); // RTI
    assert_eq!(cpu.registers().pc, 0x0400);

    cpu.step(&mut mem); // FIRQ re-fires
    assert_eq!(cpu.registers().pc, 0x0600, "FIRQ should re-fire after RTI");
}

#[test]
fn irq_masked_while_handler_runs() {
    // The IRQ line is held but the I bit is set during the handler — the CPU
    // must NOT take a second IRQ entry while inside the handler.
    let (mut cpu, mut mem) = setup_irq_test();
    // Write a two-NOP handler before RTI to give us something to step through
    mem.mem[0x0500] = 0x12; // NOP
    mem.mem[0x0501] = 0x12; // NOP
    mem.mem[0x0502] = 0x3B; // RTI

    cpu.set_irq(true);
    cpu.step(&mut mem); // takes IRQ → 0x0500
    assert_eq!(cpu.registers().pc, 0x0500);

    cpu.step(&mut mem); // NOP — I bit set, IRQ masked
    assert_eq!(
        cpu.registers().pc,
        0x0501,
        "should advance through handler, not re-enter IRQ"
    );

    cpu.step(&mut mem); // NOP
    assert_eq!(cpu.registers().pc, 0x0502);
}

#[test]
fn set_irq_false_de_asserts_line() {
    let (mut cpu, mut mem) = setup_irq_test();

    cpu.set_irq(true);
    cpu.step(&mut mem); // takes IRQ
    assert_eq!(cpu.registers().pc, 0x0500);

    // Peripheral services itself and de-asserts the line
    cpu.set_irq(false);

    cpu.step(&mut mem); // RTI → back to 0x0400
    cpu.step(&mut mem); // IRQ de-asserted — should execute NOP, not re-enter handler
    assert_eq!(
        cpu.registers().pc,
        0x0401,
        "IRQ de-asserted, should run program"
    );
}

#[test]
fn cwai_entry_wait_and_wakeup_cycles() {
    let interrupts = [
        (crate::cpu::VEC_NMI, Cpu::trigger_nmi as fn(&mut Cpu)),
        (crate::cpu::VEC_IRQ, |cpu| cpu.set_irq(true)),
        (crate::cpu::VEC_FIRQ, |cpu| cpu.set_firq(true)),
    ];

    for (vector, signal_interrupt) in interrupts {
        let (mut cpu, mut mem) = setup(&[0x3C, 0xAF], 0x0400); // CWAI enables IRQ and FIRQ
        let saved_flags = CC_H | CC_N | CC_C;
        let initial = Registers {
            d: 0x1234,
            dp: 0x56,
            x: 0x789A,
            y: 0xBCDE,
            u: 0xF123,
            s: 0x0C00,
            pc: 0x0400,
            cc: ConditionCodes::from_byte(saved_flags | CC_F | CC_I),
        };
        *cpu.registers_mut() = initial;
        mem.write_bytes(vector, &[0x05, 0x00]);
        mem.write_bytes(0x0500, &[0x3B]); // RTI

        assert_eq!(cpu.step(&mut mem), 16, "CWAI entry");
        assert_eq!(cpu.registers().pc, 0x0402);
        assert_eq!(cpu.registers().s, 0x0BF4, "CWAI stacks 12 bytes");
        mem.writes.clear();

        for _ in 0..3 {
            assert_eq!(cpu.step(&mut mem), 1, "CWAI idle");
            assert_eq!(cpu.registers().pc, 0x0402);
        }

        signal_interrupt(&mut cpu);
        assert_eq!(cpu.step(&mut mem), 4, "wakeup via vector {vector:#06x}");
        assert_eq!(cpu.registers().pc, 0x0500);
        assert_eq!(cpu.registers().s, 0x0BF4);
        assert!(mem.writes.is_empty(), "CWAI wakeup reuses the saved frame");

        // Simulate handler clobbers while keeping both interrupt lines masked.
        {
            let mut regs = cpu.registers_mut();
            regs.d = 0;
            regs.dp = 0;
            regs.x = 0;
            regs.y = 0;
            regs.u = 0;
            regs.cc = ConditionCodes::from_byte(CC_F | CC_I);
        }

        cpu.step(&mut mem); // RTI
        let restored = cpu.registers();
        assert_eq!(restored.d, initial.d);
        assert_eq!(restored.dp, initial.dp);
        assert_eq!(restored.x, initial.x);
        assert_eq!(restored.y, initial.y);
        assert_eq!(restored.u, initial.u);
        assert_eq!(restored.s, initial.s, "RTI after vector {vector:#06x}");
        assert_eq!(restored.pc, 0x0402);
        assert_eq!(restored.cc.to_byte(), saved_flags | CC_E);
    }
}

#[test]
fn apply_signals_nmi_edge_detection() {
    // apply_signals must trigger NMI only on the rising edge, not while held.
    let (mut cpu, mut mem) = setup(&[0x12], 0x0400);
    cpu.registers_mut().s = 0x0C00; // arm NMI
    mem.mem[0xFFFC] = 0x05;
    mem.mem[0xFFFD] = 0x00;
    mem.mem[0x0500] = 0x3B; // RTI

    cpu.apply_signals(BusSignals::NMI);
    cpu.step(&mut mem); // takes NMI
    assert_eq!(cpu.registers().pc, 0x0500);

    cpu.step(&mut mem); // RTI
    assert_eq!(cpu.registers().pc, 0x0400);

    cpu.apply_signals(BusSignals::NMI);
    cpu.step(&mut mem); // must NOT re-trigger NMI
    assert_eq!(cpu.registers().pc, 0x0401, "held NMI must not re-trigger");
}

#[test]
fn held_reset_idles_without_bus_access_and_releases_halt() {
    let (mut cpu, mut mem) = setup(&[0x14], 0x0400); // XHCF
    cpu.step(&mut mem);
    assert!(cpu.halted());
    assert_eq!(cpu.step(&mut mem), 0);
    let halted_pc = cpu.registers().pc;
    let halt_cycles = cpu.cycles();
    mem.reads.clear();

    cpu.apply_signals(BusSignals::RESET);
    for _ in 0..3 {
        assert_eq!(cpu.step(&mut mem), 1);
        assert_eq!(cpu.registers().pc, halted_pc);
    }
    assert_eq!(cpu.cycles(), halt_cycles + 3);
    assert!(mem.reads.is_empty());
    assert!(mem.writes.is_empty());

    mem.set_reset_vector(0x0500);
    mem.mem[0x0500] = 0x12; // NOP
    cpu.apply_signals(BusSignals::EMPTY);
    assert_eq!(cpu.step(&mut mem), 6);
    assert_eq!(cpu.cycles(), 6);
    assert_eq!(mem.reads, [0xFFFE, 0xFFFF]);
    assert_eq!(cpu.registers().pc, 0x0500);
    assert!(!cpu.halted());
    assert!(cpu.registers().cc.irq_inhibit());
    assert!(cpu.registers().cc.firq_inhibit());
    assert_eq!(cpu.step(&mut mem), 2);
    assert_eq!(cpu.registers().pc, 0x0501);
}

#[test]
fn run_counts_elapsed_cycles_across_a_pending_reset() {
    let (mut cpu, mut mem) = setup(&[0x20, 0xFE], 0x0400); // BRA to itself
    assert_eq!(cpu.run(&mut mem, 30), 30);
    cpu.apply_signals(BusSignals::RESET);
    cpu.apply_signals(BusSignals::EMPTY);

    assert_eq!(cpu.run(&mut mem, 9), 9); // RESET release (6), then BRA (3)
    assert_eq!(cpu.cycles(), 9);
    assert_eq!(cpu.registers().pc, 0x0400);
}

#[test]
fn reset_preserves_held_interrupt_levels() {
    for (signal, vector, set_line) in [
        (
            BusSignals::IRQ,
            crate::cpu::VEC_IRQ,
            Cpu::set_irq as fn(&mut Cpu, bool),
        ),
        (BusSignals::FIRQ, crate::cpu::VEC_FIRQ, Cpu::set_firq),
    ] {
        let (mut cpu, mut mem) = setup(&[0x12], 0x0400); // NOP
        mem.write_bytes(vector, &[0x05, 0x00]);
        cpu.apply_signals(signal | BusSignals::RESET);
        cpu.apply_signals(signal);
        assert_eq!(cpu.step(&mut mem), 6);

        assert_eq!(cpu.step(&mut mem), 2); // Interrupt is masked after reset.
        {
            let mut regs = cpu.registers_mut();
            regs.s = 0x0C00;
            regs.cc = ConditionCodes::from_byte(0);
        }
        cpu.step(&mut mem); // The unchanged pin level is still asserted.
        assert_eq!(cpu.registers().pc, 0x0500);

        cpu.reset(&mut mem);
        set_line(&mut cpu, false);
        {
            let mut regs = cpu.registers_mut();
            regs.s = 0x0C00;
            regs.cc = ConditionCodes::from_byte(0);
        }
        assert_eq!(cpu.step(&mut mem), 2);
        cpu.apply_signals(signal);
        cpu.step(&mut mem); // A snapshot can reassert the directly cleared pin.
        assert_eq!(cpu.registers().pc, 0x0500);
    }
}

#[test]
fn reset_clears_pending_nmi_without_retriggering_a_held_pin() {
    let (mut cpu, mut mem) = setup(&[0x12], 0x0400); // NOP
    mem.write_bytes(crate::cpu::VEC_NMI, &[0x05, 0x00]);
    cpu.registers_mut().s = 0x0C00;
    cpu.apply_signals(BusSignals::NMI);
    cpu.apply_signals(BusSignals::NMI | BusSignals::RESET);
    cpu.apply_signals(BusSignals::NMI);
    assert_eq!(cpu.step(&mut mem), 6);

    cpu.registers_mut().s = 0x0C00; // Re-arm NMI after reset.
    cpu.apply_signals(BusSignals::NMI);
    assert_eq!(cpu.step(&mut mem), 2);
    cpu.apply_signals(BusSignals::EMPTY);
    cpu.apply_signals(BusSignals::NMI);
    cpu.step(&mut mem);
    assert_eq!(cpu.registers().pc, 0x0500);
}
