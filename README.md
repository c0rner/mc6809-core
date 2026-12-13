# mc6809-core

mc6809-core is a small, focused Rust library implementing the Motorola 6809 CPU for use in emulators, tools, and testing harnesses. It provides a `Cpu` implementation capable of executing 6809 instructions against any memory system that implements the `Memory` trait.

Features
- Accurate 6809 instruction execution and addressing modes
- A `Memory` trait for pluggable memory and I/O backends, with side-effect-free inspection via `peek`
- A `Clocked` trait for peripheral timing and interrupt signal delivery, kept separate from memory access
- Lightweight API suitable for embedding in emulators, disassemblers, and debuggers
- A `no_std` library for bare-metal and other targets without the standard library

[![Crates.io][crates-badge]][crates-url]
[![Apache licensed][license-badge]][license-url]

[crates-badge]: https://img.shields.io/crates/v/mc6809-core
[crates-url]: https://crates.io/crates/mc6809-core
[license-badge]: https://img.shields.io/badge/license-Apache_2.0-blue.svg
[license-url]: https://github.com/c0rner/mc6809-core/blob/main/LICENSE

Quick example
```rust
use mc6809_core::{Cpu, Memory};

struct FlatRam([u8; 65536]);

impl Memory for FlatRam {
    fn read(&mut self, addr: u16) -> u8 { self.peek(addr) }
    fn peek(&self, addr: u16) -> u8 { self.0[addr as usize] }
    fn write(&mut self, addr: u16, val: u8) { self.0[addr as usize] = val; }
}

let mut mem = FlatRam([0; 65536]);
// Place a reset vector pointing to 0x0400
mem.0[0xFFFE] = 0x04;
mem.0[0xFFFF] = 0x00;
// Place a NOP at 0x0400
mem.0[0x0400] = 0x12;

let mut cpu = Cpu::new();
cpu.reset(&mut mem);
assert_eq!(cpu.registers().pc, 0x0400);
assert_eq!(mem.peek(cpu.registers().pc), 0x12);
cpu.step(&mut mem);
assert_eq!(cpu.registers().pc, 0x0401);
```

CPU reads use `Memory::read`, which can trigger device behavior such as clearing an
interrupt flag. Debuggers and disassemblers can call `Memory::peek` through a shared
reference to inspect the same address without triggering that behavior.

If a system implements both traits, pass it to the CPU for memory access and call
`Clocked::tick` from the host loop. `Cpu::apply_signals` tracks pin levels and NMI
edges. Sample the pins before the first instruction:

```rust
let pins = system.tick(0);
cpu.apply_signals(pins);
if !pins.contains(BusSignals::RESET) {
    cpu.reset(&mut system);
    cpu.apply_signals(system.tick(0));
}

loop {
    let cycles = cpu.step(&mut system);
    if cycles == 0 {
        break;
    }
    cpu.apply_signals(system.tick(cycles));
}
```

While RESET is held, each CPU step consumes one idle cycle without accessing
memory. The first step after release fetches the reset vector. For a board-wide
reset, restore the memory map and peripherals before that fetch. To let a
watchdog wake a halted CPU, keep advancing peripheral time after a zero-cycle
step and deliver the resulting pin snapshots.

The individual `cpu.set_irq()`, `cpu.set_firq()`, and `cpu.trigger_nmi()` methods are
still available for simpler setups where NMI edge detection is handled by the caller.

### RESET timing

The instruction-stepped core charges four cycles for the first `Cpu::step`
after RESET is released. It reads only the two vector bytes. The next step
fetches the first opcode.

[Motorola's MC6809 datasheet, Figure 6, notes 1 and 3](https://m-eicher.de/wp-content/uploads/2023/03/Computer_MC6809_DataSheet.pdf#page=7)
shows `$FFFE` on the address bus while RESET is held. The cycle-accurate
core will need to account for the following six cycles between release and
the first opcode fetch.

| Cycle after release | Address bus | Activity |
| --- | --- | --- |
| 1–3 | `$FFFE` | Reset recovery |
| 4 | `$FFFE` | Read the high byte of the new PC |
| 5 | `$FFFF` | Read the low byte of the new PC |
| 6 | `$FFFF` | Internal cycle (dummy access) |

Motorola notes that parts with date codes beginning with `7F` or `5A`
come out of RESET one cycle earlier than shown.

Behavior notes
- Illegal opcodes set `Cpu::illegal()` but do not halt the CPU by default. This matches the default 6809-style execution model and leaves trap/stop policy to the host. You can configure the CPU to automatically halt on illegal instructions using `Cpu::new().with_halt_on_invalid(true)`.
- Repeated page-prefix chaining (`0x10`/`0x11` after an initial page prefix) is intentionally not implemented. Only a single leading page prefix is recognised.

Building and testing
- Build: `cargo build` (run in the workspace or this crate)
- Test: `cargo test`

Contributing
- Contributions, bug reports and improvements are welcome — open an issue or pull request in the main repository.
