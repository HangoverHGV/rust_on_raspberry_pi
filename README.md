# Rust on Raspberry Pi Pico — LED Blink

A bare-metal Rust LED blink program for the Raspberry Pi Pico (RP2040). This README documents the full journey of getting this working, including every problem encountered and how it was solved.

---

## What this does

Blinks the onboard LED (GPIO25) on a Raspberry Pi Pico at roughly 0.5 Hz using the system clock for timing. No OS, no runtime, no HAL abstraction magic — just bare metal Rust running directly on the RP2040's Cortex-M0+ core.

---

## Final project structure

```
.
├── .cargo/
│   └── config.toml       # Build target and runner configuration
├── src/
│   └── main.rs           # Application code
├── build.rs              # Copies memory.x into OUT_DIR for the linker
├── memory.x              # Linker script: flash/RAM layout for the RP2040
├── Cargo.toml            # Dependencies
└── Cargo.lock
```

---

## How to build and flash

### Prerequisites

```bash
# Install the Cortex-M0+ target
rustup target add thumbv6m-none-eabi

# Install the ELF-to-UF2 flasher
cargo install elf2uf2-rs
```

### Flash

1. Hold the **BOOTSEL** button on the Pico while plugging it into USB
2. Release BOOTSEL — it mounts as a USB drive called `RPI-RP2`
3. Run:

```bash
cargo run --release
```

`elf2uf2-rs -d` automatically finds the mounted Pico, converts the ELF binary to UF2 format, and copies it. The Pico reboots immediately and starts blinking.

---

## The journey — problems encountered in order

### Problem 1: Wrong target hardware entirely

The project started with **STM32F411** configuration (a completely different microcontroller). The initial `Cargo.toml` had:

```toml
[dependencies.stm32f4xx-hal]
version = "0.12"
features = ["rt", "stm32f411"]
```

The actual hardware was a **Raspberry Pi Pico (RP2040)** — a dual-core Cortex-M0+ chip made by Raspberry Pi, with nothing in common with the STM32F4 family. Everything had to be replaced.

---

### Problem 2: `embedded-hal` version conflict in the STM32 setup (historical)

Before switching to the Pico, the STM32 code produced this error:

```
error[E0432]: unresolved import `embedded_hal_one::digital::blocking`
```

`stm32f4xx-hal 0.12` internally renamed the `embedded-hal 1.0` crate to `embedded_hal_one`, but the project pinned `embedded-hal = "0.2"` in `Cargo.toml`, which created a version conflict — both `0.2.7` and `1.0.0` ended up in the dependency graph with incompatible types.

**Fix:** Remove the explicit `embedded-hal = "0.2"` pin and upgrade `stm32f4xx-hal` to `0.21` (the version that properly targets `embedded-hal 1.0`). Also removed the `rt` feature which no longer exists in `0.21+`.

---

### Problem 3: `Cargo.toml` keys in the wrong file

The original `Cargo.toml` had:

```toml
[build]
target = "thumbv7em-none-eabihf"

[target.thumbv7em-none-eabihf]
runner = "probe-run --chip STM32F411CEUx"
```

Cargo reported these as warnings:

```
warning: unused manifest key: build
warning: unused manifest key: target.thumbv7em-none-eabihf.runner
```

These keys belong in `.cargo/config.toml`, not `Cargo.toml`. Because they were ignored, Cargo defaulted to building for the **host machine** (`x86_64-unknown-linux-gnu`) instead of the ARM target, which caused linker errors like `undefined symbol: __libc_start_main` — the Linux C runtime being pulled in for an embedded binary.

**Fix:** Create `.cargo/config.toml` with the correct keys and remove them from `Cargo.toml`.

---

### Problem 4: `panic = "abort"` missing

After fixing the target, this error appeared:

```
error: unwinding panics are not supported without std
```

`no_std` targets cannot use the default `panic = "unwind"` strategy because stack unwinding requires OS support. The precompiled `core` library is built with `panic = "unwind"` by default, and on a bare-metal target there is nothing to unwind into.

**Fix:** Add to both profiles in `Cargo.toml`:

```toml
[profile.dev]
panic = "abort"

[profile.release]
panic = "abort"
```

---

### Problem 5: Switching to RP2040 — completely new HAL

Switching from STM32 to Pico required replacing the entire dependency set:

| Old (STM32) | New (RP2040) |
|---|---|
| `stm32f4xx-hal` | `rp2040-hal` |
| `thumbv7em-none-eabihf` | `thumbv6m-none-eabi` |
| `stm32::Peripherals` | `pac::Peripherals` |
| `48.MHz()` clocks | `init_clocks_and_plls()` |
| GPIO via GPIOC.split() | GPIO via `Sio` + `Pins` |

The RP2040 also requires two additional crates that STM32 doesn't:
- `rp2040-boot2`: A 256-byte second-stage bootloader blob that must be embedded at the very start of flash (`0x10000000`). Without it the chip won't boot.
- `embedded-hal = "1.0"`: The GPIO trait (`OutputPin`) is not re-exported directly from `rp2040-hal`'s namespace; it must be imported explicitly.

---

### Problem 6: `critical-section` feature conflict

```
error: You must set at most one of these Cargo features: restore-state-none,
restore-state-bool, restore-state-u8, ...
```

Two crates were both trying to configure `critical-section` with different internal state types:
- `cortex-m` with `features = ["critical-section-single-core"]` uses `restore-state-bool`
- `rp2040-hal` with `features = ["critical-section-impl"]` uses `restore-state-u8`

These are mutually exclusive at the `critical-section` crate level.

**Fix:** Remove `critical-section-single-core` from `cortex-m` and let `rp2040-hal` own the implementation entirely. Only one crate in the dependency graph may provide a `critical-section` implementation.

---

### Problem 7: `edition = "2024"` requires `unsafe` on `link_section`

```
error: unsafe attribute used without unsafe
  --> src/main.rs:13:3
   |
13 | #[link_section = ".boot2"]
   |   ^^^^^^^^^^^^ usage of unsafe attribute
```

Rust edition 2024 made `#[link_section]` an unsafe attribute, because placing data in arbitrary linker sections can violate memory safety (e.g., placing code in RAM marked read-only, or data in flash that gets written). Earlier editions allowed it without `unsafe`.

**Fix:**

```rust
#[unsafe(link_section = ".boot2")]
```

---

### Problem 8: GPIO and clock traits not in scope

```
error[E0599]: no method named `set_high` found for struct `rp2040_hal::gpio::Pin<I, F, P>`
```

In `embedded-hal 1.0`, traits are no longer automatically in scope via a `prelude`. The `OutputPin` trait (which provides `set_high`, `set_low`, `set_state`) must be explicitly imported. Same for the `Clock` trait which provides `.freq()` on clock objects.

**Fix:** Import the traits directly:

```rust
use embedded_hal::digital::OutputPin;
use rp2040_hal::clocks::{init_clocks_and_plls, Clock};
```

---

### Problem 9: No debug probe — using USB bootloader instead

The `cargo embed` command (used for flashing via a debug probe like ST-Link or J-Link) failed with:

```
Error No connected probes were found.
```

The Raspberry Pi Pico does not need an external debug probe to flash firmware. It has a built-in USB bootloader: hold BOOTSEL on power-up and it presents itself as a USB mass storage device. Dropping a `.uf2` file onto it flashes the firmware.

**Fix:** Install `elf2uf2-rs` and configure it as the runner:

```bash
cargo install elf2uf2-rs
```

```toml
# .cargo/config.toml
[target.thumbv6m-none-eabi]
runner = "elf2uf2-rs -d"
```

The `-d` flag means "auto-deploy" — it finds the mounted Pico and copies the UF2 automatically.

---

### Problem 10: `memory.x` not picked up — ELF entry point was `0x0`

This was the most subtle and difficult problem. After switching to the correct target and flashing via UF2:

```
Error: "entry point is not in mapped part of file"
```

`readelf` confirmed the problem:

```
Entry point 0x0
LOAD  0x000000 0x00010000 0x00010000 0x00194  (only .boot2 section!)
```

The ELF binary contained only the 256-byte boot2 blob. The actual program — `.text`, reset vector, everything — was missing. The entry point was `0x0` instead of somewhere in flash (`0x10000100+`).

**Root cause:** `cortex-m-rt` generates `link.x`, its master linker script. Near the top it does:

```
INCLUDE memory.x
```

This searches the linker's `-L` search path for `memory.x`. Our `build.rs` emitted `memory.x` into `OUT_DIR` and registered it via `cargo:rustc-link-search`. However, Cargo orders the `-L` flags so that `cortex-m-rt`'s own `OUT_DIR` comes **before** ours. Since `cortex-m-rt` doesn't ship a `memory.x` of its own, the linker should fall through to ours — but `ld.lld` stops searching after the first directory that doesn't produce a match when `INCLUDE` is used in a linker script (behaviour differs from the `-l` flag).

The result: `memory.x` was never included. Without the `MEMORY {}` block, `cortex-m-rt`'s linker script had no regions to place `.text` or `.data` into, so they were silently discarded.

**Fix:** Pass the linker script explicitly via `rustflags` in `.cargo/config.toml`, which forces `link.x` to be loaded in a context where our `-L` path is already registered:

```toml
[target.thumbv6m-none-eabi]
rustflags = [
    "-C", "link-arg=-Tlink.x",
    "-C", "link-arg=--nmagic",
]
```

`--nmagic` disables page alignment of sections, which is correct for embedded targets where there is no virtual memory and section alignment padding wastes flash space.

After this, `readelf` showed the correct layout:

```
Entry point 0x100001c1         ← Thumb bit set, in flash
LOAD  0x10000000  (boot2)
LOAD  0x10000100  (vectors + code)
LOAD  0x20000000  (RAM / .bss)
```

---

## Final file contents

### `Cargo.toml`

```toml
[package]
name = "rust_raspberry_pi"
version = "0.1.0"
edition = "2024"

[dependencies]
cortex-m = "0.7"
cortex-m-rt = "0.7"
panic-halt = "0.2"
embedded-hal = "1.0"

[dependencies.rp2040-hal]
version = "0.10"
features = ["rt", "critical-section-impl"]

[dependencies.rp2040-boot2]
version = "0.3"

[profile.dev]
debug = true
panic = "abort"

[profile.release]
lto = true
panic = "abort"
```

### `.cargo/config.toml`

```toml
[build]
target = "thumbv6m-none-eabi"

[target.thumbv6m-none-eabi]
runner = "elf2uf2-rs -d"
rustflags = [
    "-C", "link-arg=-Tlink.x",
    "-C", "link-arg=--nmagic",
]
```

### `memory.x`

```
MEMORY {
    BOOT2 : ORIGIN = 0x10000000, LENGTH = 0x100
    FLASH : ORIGIN = 0x10000100, LENGTH = 2048K - 0x100
    RAM   : ORIGIN = 0x20000000, LENGTH = 256K
}

EXTERN(BOOT2_FIRMWARE)

SECTIONS {
    .boot2 ORIGIN(BOOT2) :
    {
        KEEP(*(.boot2));
    } > BOOT2
} INSERT BEFORE .text;
```

The RP2040's flash is external SPI flash (not internal). The chip's ROM bootloader at reset copies the first 256 bytes from flash (`0x10000000`), verifies a CRC, and executes it. That 256-byte second-stage bootloader then sets up the SPI flash for XIP (execute-in-place) and jumps to the application at `0x10000100`. The `BOOT2` region and the `INSERT BEFORE .text` section ensure the boot2 blob lands exactly at the right address.

### `build.rs`

```rust
use std::env;
use std::fs::File;
use std::io::Write;
use std::path::PathBuf;

fn main() {
    let out = PathBuf::from(env::var("OUT_DIR").unwrap());
    File::create(out.join("memory.x"))
        .unwrap()
        .write_all(include_bytes!("memory.x"))
        .unwrap();
    println!("cargo:rustc-link-search={}", out.display());
    println!("cargo:rerun-if-changed=memory.x");
    println!("cargo:rerun-if-changed=build.rs");
}
```

`cortex-m-rt`'s `link.x` does `INCLUDE memory.x` and searches `-L` paths. This build script copies `memory.x` into `OUT_DIR` and registers that directory as a search path so the linker can find it.

### `src/main.rs`

```rust
#![no_std]
#![no_main]

use cortex_m_rt::entry;
use panic_halt as _;
use rp2040_hal::{
    clocks::{init_clocks_and_plls, Clock},
    gpio::PinState,
    pac,
    sio::Sio,
    watchdog::Watchdog,
};
use embedded_hal::digital::OutputPin;

#[unsafe(link_section = ".boot2")]
#[used]
pub static BOOT2: [u8; 256] = rp2040_boot2::BOOT_LOADER_GENERIC_03H;

const XTAL_FREQ_HZ: u32 = 12_000_000;

#[entry]
fn main() -> ! {
    let mut dp = pac::Peripherals::take().unwrap();
    let mut watchdog = Watchdog::new(dp.WATCHDOG);

    let clocks = init_clocks_and_plls(
        XTAL_FREQ_HZ,
        dp.XOSC,
        dp.CLOCKS,
        dp.PLL_SYS,
        dp.PLL_USB,
        &mut dp.RESETS,
        &mut watchdog,
    )
    .ok()
    .unwrap();

    let sio = Sio::new(dp.SIO);
    let pins = rp2040_hal::gpio::Pins::new(
        dp.IO_BANK0,
        dp.PADS_BANK0,
        sio.gpio_bank0,
        &mut dp.RESETS,
    );

    let mut led = pins.gpio25.into_push_pull_output();

    loop {
        led.set_state(PinState::High).unwrap();
        cortex_m::asm::delay(clocks.system_clock.freq().raw() / 2);
        led.set_state(PinState::Low).unwrap();
        cortex_m::asm::delay(clocks.sysclk().raw() / 2);
    }
}
```

Key points:
- `#![no_std]` — no standard library; only `core`
- `#![no_main]` — no C runtime `main()` entry; `cortex-m-rt` provides the reset vector
- `BOOT2` static — the 256-byte second-stage bootloader blob placed at `0x10000000` via `link_section`
- `XTAL_FREQ_HZ = 12_000_000` — the Pico's onboard crystal is 12 MHz (not the more common 8 MHz or 16 MHz)
- `init_clocks_and_plls` — sets up the PLL to run the system clock at 125 MHz from the 12 MHz crystal
- `Watchdog` must be initialized before clocks because the clock initialization routine feeds the watchdog internally
- `Sio` (Single-cycle I/O) is the RP2040's GPIO controller; pins are accessed through it
- `cortex_m::asm::delay(n)` burns exactly `n` CPU cycles — at 125 MHz, `freq().raw() / 2` = 62,500,000 cycles = 0.5 seconds per half-period
