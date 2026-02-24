# Multiprocessing & Serial Communication on the Raspberry Pi Pico

A complete reference for the dual-core architecture and USB CDC serial implementation
in this bare-metal Rust project.

---

## Table of Contents

1. [Hardware Overview](#1-hardware-overview)
2. [Dual-Core RP2040 Architecture](#2-dual-core-rp2040-architecture)
3. [Serial Communication — USB CDC, No Physical Connector](#3-serial-communication--usb-cdc-no-physical-connector)
4. [Inter-Core Communication via SIO FIFO](#4-inter-core-communication-via-sio-fifo)
5. [Core 0 — Buttons and LED](#5-core-0--buttons-and-led)
6. [Core 1 — USB Polling and OLED Updates](#6-core-1--usb-polling-and-oled-updates)
7. [OLED Display](#7-oled-display)
8. [Module Structure](#8-module-structure)
9. [Pin Assignments and Wiring](#9-pin-assignments-and-wiring)
10. [Python Test Script](#10-python-test-script)
11. [Data Flow End-to-End](#11-data-flow-end-to-end)
12. [Key Crates and Versions](#12-key-crates-and-versions)

---

## 1. Hardware Overview

| Component | Part |
|-----------|------|
| Microcontroller | Raspberry Pi Pico (RP2040) |
| CPU | Dual-core ARM Cortex-M0+ @ 125 MHz |
| Flash | 2 MB QSPI |
| RAM | 264 KB SRAM |
| Display | SSD1306 OLED, 128×32 px, I2C |
| Buttons | 2× tactile switches, active-low, internal pull-up |
| Serial | **USB CDC (virtual COM port over the native micro-USB cable)** |

> **Critical note:** This project uses USB CDC serial — the same micro-USB cable you
> use to power or flash the Pico. **No external USB-to-serial adapter, no FTDI chip,
> no physical serial connector of any kind is required.** The RP2040 implements the
> USB stack in firmware and presents itself to the host OS as a standard CDC ACM
> (virtual COM port) device.

---

## 2. Dual-Core RP2040 Architecture

The RP2040 has two independent Cortex-M0+ cores that share the same memory space.
They run simultaneously and communicate exclusively through the **SIO FIFO** hardware
(described in section 4).

```
┌─────────────────────────────────────────────────────────────────┐
│                        RP2040 Chip                               │
│                                                                   │
│  ┌─────────────────────────┐   ┌─────────────────────────────┐  │
│  │        CORE 0           │   │          CORE 1              │  │
│  │                         │   │                              │  │
│  │  • Clock/PLL init       │   │  • USB CDC stack polling     │  │
│  │  • GPIO pin init        │   │  • Reads incoming bytes      │  │
│  │  • OLED init            │   │  • Updates OLED row 0        │  │
│  │  • USB init             │   │  • Receives btn events       │  │
│  │  • Spawn Core 1         │   │  • Updates OLED row 1        │  │
│  │  • Poll GP14 (Btn A)    │   │  • Notifies Core 0 of data   │  │
│  │  • Poll GP15 (Btn B)    │   │                              │  │
│  │  • Toggle LED (GP25)    │   └──────────────┬──────────────┘  │
│  │  • Blink on USB data    │                  │                  │
│  └───────────┬─────────────┘                  │                  │
│              │           SIO FIFO (hardware)  │                  │
│              └───────────────────────────────►│                  │
│              ◄───────────────────────────────-┘                  │
│                                                                   │
└─────────────────────────────────────────────────────────────────┘
```

### Startup sequence

1. Core 0 initialises all hardware (clocks, GPIO, I2C, OLED, USB).
2. Core 0 spawns Core 1 using `rp2040_hal::multicore::Multicore`, passing ownership
   of the USB device, serial port, display, and the system clock frequency.
3. Both cores run independently from this point onward.

### Stack allocation

Core 1 needs its own stack. It is declared as a `static mut` in `main.rs`:

```rust
static mut CORE1_STACK: Stack<4096> = Stack::new();
```

4 KB is sufficient for the USB polling loop and OLED rendering calls.

---

## 3. Serial Communication — USB CDC, No Physical Connector

### What is USB CDC?

USB CDC (Communications Device Class) is a USB standard that allows a microcontroller
to appear as a serial port to the host computer. The operating system installs a
standard driver and exposes a device such as:

| Platform | Device path |
|----------|-------------|
| Linux | `/dev/ttyACM0` (or `ttyACM1`, `ttyACM2`, …) |
| macOS | `/dev/cu.usbmodemXXXX` |
| Windows | `COM3` (or `COM4`, `COM5`, …) |

No special driver, no USB-to-serial adapter, no FTDI chip, no extra cable, no
breadboard wiring. You plug in the same micro-USB cable you already use to power or
flash the Pico, and a virtual serial port appears on your computer.

### How it is implemented in this project

The USB stack lives in `src/usb_serial.rs`. Three crates are involved:

| Crate | Role |
|-------|------|
| `rp2040-hal` | Provides the low-level `UsbBus` driver for the RP2040 USB peripheral |
| `usb-device` v0.3 | USB device framework (enumeration, descriptors, state machine) |
| `usbd-serial` v0.2 | CDC ACM class implementation (the virtual serial port layer) |

#### Static allocator

The `UsbBusAllocator` must live for `'static` because `UsbDevice` and `SerialPort`
both borrow it. In a `no_std` environment there is no heap, so we use a
`MaybeUninit` static:

```rust
use core::mem::MaybeUninit;
static mut USB_BUS: MaybeUninit<UsbBusAllocator<UsbBus>> = MaybeUninit::uninit();
```

It is written exactly once during `init()` using raw pointer operations (required
by Rust Edition 2024 to avoid creating references to mutable statics):

```rust
let bus_ref: &'static UsbBusAllocator<UsbBus> = unsafe {
    (&raw mut USB_BUS).write(MaybeUninit::new(UsbBusAllocator::new(bus)));
    (*(&raw const USB_BUS)).assume_init_ref()
};
```

#### USB device descriptor

```rust
let usb_dev = UsbDeviceBuilder::new(bus_ref, UsbVidPid(0x16c0, 0x27dd))
    .strings(&[StringDescriptors::default()
        .manufacturer("Pico Demo")
        .product("USB Serial")
        .serial_number("0001")])
    .unwrap()
    .device_class(2)   // 2 = CDC
    .build();
```

VID `0x16c0` / PID `0x27dd` is the well-known "Van Ooijen Technische Informatica"
pair used for CDC demo devices. The host OS will show this as "USB Serial" in device
manager.

> Note: The Pico's own bootloader uses VID `0x2E8A`. After your firmware starts, the
> USB re-enumerates with the VID/PID above. The Python script's auto-detect logic
> checks for `0x2E8A` first (Pico bootloader) and falls back to the `ttyACM*` glob,
> so it will find your device either way.

#### Polling requirement

The USB CDC state machine must be called frequently. If `usb_dev.poll()` is not
called at least once every 1 ms, the host may consider the device unresponsive.
Core 1 calls `usb_serial::poll()` every ~8 µs (1 000 CPU cycles at 125 MHz):

```rust
const POLL_CYCLES: u32 = 1_000;
// ...
if usb_serial::poll(&mut usb_dev, &mut serial) {
    // data is available
}
cortex_m::asm::delay(POLL_CYCLES);
```

This is why the USB work is on its own core: a 8 µs poll interval would make the
button-debounce logic on Core 0 impossible to implement cleanly.

#### Reading data

```rust
pub fn read(serial: &mut Serial<'_>, buf: &mut [u8]) -> usize {
    match serial.read(buf) {
        Ok(n) => n,
        Err(_) => 0,
    }
}
```

The function returns 0 if nothing is available (non-blocking). The 64-byte buffer
in Core 1 is large enough for any message the Python script sends (max 21 bytes).

---

## 4. Inter-Core Communication via SIO FIFO

### Hardware

The RP2040's SIO (Single-cycle IO) peripheral includes two hardware FIFOs, one in
each direction. Each FIFO holds 8 entries of 32 bits. Communication is lock-free —
no mutexes, no critical sections — because each FIFO has a single producer (one
core) and a single consumer (the other core).

```
Core 0  ──[FIFO 0→1]──►  Core 1
Core 1  ──[FIFO 1→0]──►  Core 0
```

### Message protocol (src/messages.rs)

```rust
pub const BTN_A_PRESSED:    u32 = 0x01;  // Core 0 → Core 1
pub const BTN_B_PRESSED:    u32 = 0x02;  // Core 0 → Core 1
pub const UART_MSG_RECEIVED: u32 = 0x10; // Core 1 → Core 0
```

The values are arbitrary non-zero `u32` constants. Only one byte of the 32 bits is
used; the remaining bits are zero. This leaves room to encode short payloads in the
upper bits if the protocol is extended later.

### Core 0 sending (non-blocking)

```rust
sio.fifo.write(BTN_A_PRESSED);
```

`write()` drops the message silently if the FIFO is full. Because button events are
edge-triggered (at most one per debounce period of ~1 ms) and Core 1 drains the FIFO
every ~8 µs, overflow never occurs in practice.

### Core 1 sending (with spin-wait)

Core 1 waits until the FIFO is ready before writing, because a missed
`UART_MSG_RECEIVED` would mean the LED never flashes:

```rust
while sio.fifo_st().read().rdy().bit_is_clear() {
    cortex_m::asm::nop();
}
sio.fifo_wr().write(|w| unsafe { w.bits(UART_MSG_RECEIVED) });
cortex_m::asm::sev();   // wake Core 0 if it is sleeping in wfi
```

`sev()` (Send Event) ensures Core 0 exits `wfi` immediately instead of waiting for
its next timer interrupt.

### Core 0 receiving (non-blocking)

```rust
if let Some(msg) = sio.fifo.read() {
    if msg == UART_MSG_RECEIVED {
        // flash LED 3 times
    }
}
```

### Core 1 receiving (register-level, non-blocking)

Core 1 owns the SIO register block directly because `sio.fifo` was moved into
`Multicore::new()`. It reads the FIFO status register directly:

```rust
let sio = unsafe { &*pac::SIO::ptr() };
if sio.fifo_st().read().vld().bit_is_set() {
    let msg = sio.fifo_rd().read().bits();
    match msg {
        BTN_A_PRESSED => { /* update OLED row 1 */ }
        BTN_B_PRESSED => { /* update OLED row 1 */ }
        _ => {}
    }
}
```

---

## 5. Core 0 — Buttons and LED

Core 0 runs the `#[entry]` function in `src/main.rs`. After initialising all
hardware and spawning Core 1, it enters the main loop.

### Button wiring

- GP14 — Button A
- GP15 — Button B
- Both buttons are wired between the GPIO pin and GND.
- Internal pull-up resistors are enabled in software (`into_pull_up_input()`).
- When pressed, the pin reads low (`is_low() == true`).
- When released, the pin reads high (`is_low() == false`).

No external resistors are needed.

### Edge detection

Rather than reacting on every loop iteration while a button is held, we track the
previous state and only fire on the rising edge (moment of press):

```rust
let mut prev_a = false;
let mut prev_b = false;

loop {
    let a = btn_a.is_low().unwrap();
    let b = btn_b.is_low().unwrap();

    if a && !prev_a { /* button A just pressed */ }
    if b && !prev_b { /* button B just pressed */ }

    prev_a = a;
    prev_b = b;

    cortex_m::asm::delay(DEBOUNCE_CYCLES); // ~1 ms
}
```

`DEBOUNCE_CYCLES = 125_000` gives approximately 1 ms at 125 MHz. This suppresses
contact bounce without adding noticeable lag.

### Button A — toggle LED

```rust
if a && !prev_a {
    led_on = !led_on;
    if led_on { led.set_high().unwrap(); } else { led.set_low().unwrap(); }
    sio.fifo.write(BTN_A_PRESSED);
}
```

### Button B — blink LED twice

```rust
if b && !prev_b {
    for _ in 0..2 {
        led.set_high().unwrap();
        cortex_m::asm::delay(sys_freq / 10);   // 100 ms on
        led.set_low().unwrap();
        cortex_m::asm::delay(sys_freq / 10);   // 100 ms off
    }
    if led_on { led.set_high().unwrap(); }     // restore persistent state
    sio.fifo.write(BTN_B_PRESSED);
}
```

### Reacting to USB data

When Core 1 sends `UART_MSG_RECEIVED`, Core 0 flashes the LED 3 times (50 ms on /
50 ms off) as a visual acknowledgement:

```rust
if let Some(msg) = sio.fifo.read() {
    if msg == UART_MSG_RECEIVED {
        for _ in 0..3 {
            led.set_high().unwrap();
            cortex_m::asm::delay(sys_freq / 20);
            led.set_low().unwrap();
            cortex_m::asm::delay(sys_freq / 20);
        }
        if led_on { led.set_high().unwrap(); }
    }
}
```

---

## 6. Core 1 — USB Polling and OLED Updates

Core 1 runs the `task()` function in `src/core1.rs`. It owns:

- `UsbDev<'static>` — the USB device state machine
- `Serial<'static>` — the CDC ACM serial port
- `OledDisplay` — the SSD1306 OLED

### Display state

Two 21-byte arrays hold the current OLED content. 21 characters is the maximum
that fits on one row of a 128-pixel-wide screen with `FONT_6X10` (6 pixels per
character):

```rust
let mut uart_line: [u8; 21] = *b"Waiting for data...  ";
let mut btn_line:  [u8; 21] = *b"Last btn: none       ";
```

Both are padded with spaces to ensure the full 21-character row is always rendered
(preventing ghost characters from a previous longer message).

### Main loop

```
loop {
    poll USB  ──► data available?
                    yes: read bytes, update uart_line, redraw OLED,
                         send UART_MSG_RECEIVED to Core 0 via FIFO
    check FIFO ──► message from Core 0?
                    BTN_A_PRESSED: update btn_line to "Last btn: A", redraw OLED
                    BTN_B_PRESSED: update btn_line to "Last btn: B", redraw OLED
    delay ~8 µs
}
```

### USB data → OLED update

```rust
if usb_serial::poll(&mut usb_dev, &mut serial) {
    let n = usb_serial::read(&mut serial, &mut buf);
    if n > 0 {
        uart_line = *b"                     ";   // clear with spaces
        let len = n.min(21);
        uart_line[..len].copy_from_slice(&buf[..len]);

        display::update(
            &mut display,
            core::str::from_utf8(&uart_line).unwrap_or("<utf8 err>"),
            core::str::from_utf8(&btn_line).unwrap_or(""),
        );

        // notify Core 0
        while sio.fifo_st().read().rdy().bit_is_clear() { cortex_m::asm::nop(); }
        sio.fifo_wr().write(|w| unsafe { w.bits(UART_MSG_RECEIVED) });
        cortex_m::asm::sev();
    }
}
```

---

## 7. OLED Display

The display is an SSD1306 controller driving a 128×32 monochrome OLED panel,
connected over I2C. It is driven in **buffered graphics mode**: all drawing happens
in a RAM buffer, then a single `flush()` call sends the entire framebuffer to the
display over I2C.

### Initialisation (src/display.rs)

```rust
let i2c = I2C::i2c0(i2c0, sda.reconfigure(), scl.reconfigure(),
                     400u32.kHz(), resets, sys_clock);
let interface = I2CDisplayInterface::new(i2c);
let mut display = Ssd1306::new(interface, DisplaySize128x32, DisplayRotation::Rotate0)
    .into_buffered_graphics_mode();
display.init().unwrap();
```

I2C bus speed is 400 kHz (fast mode). Pins GP4 (SDA) and GP5 (SCL) use the
RP2040's internal pull-up resistors (set via `reconfigure()`).

### Rendering two rows

```rust
Text::with_baseline(row0, Point::new(0, 0),  style, Baseline::Top).draw(display).unwrap();
Text::with_baseline(row1, Point::new(0, 18), style, Baseline::Top).draw(display).unwrap();
display.flush().unwrap();
```

Row 0 (Y=0) shows the last USB serial message.
Row 1 (Y=18) shows the last button pressed.

`FONT_6X10` is 6 pixels wide × 10 pixels tall. The 128 px screen width accommodates
⌊128 / 6⌋ = 21 characters per row.

---

## 8. Module Structure

```
src/
├── main.rs          Core 0 entry point — hardware init, button loop
├── core1.rs         Core 1 task       — USB polling, OLED updates
├── display.rs       OLED type alias, init(), update()
├── messages.rs      Inter-core FIFO protocol constants
└── usb_serial.rs    USB CDC init, poll(), read()

tools/
└── send_serial.py   Host-side Python script to send test messages
```

### src/messages.rs — the protocol contract

This file is the single source of truth for the FIFO message values. Both `main.rs`
and `core1.rs` import from it, so the encoding can never get out of sync.

### src/usb_serial.rs — ownership of the static allocator

Because `UsbBusAllocator` must be `'static` and we have no heap, the allocator lives
in a `static mut MaybeUninit`. This module encapsulates that unsafe code so neither
`main.rs` nor `core1.rs` needs to touch raw pointers.

---

## 9. Pin Assignments and Wiring

### All connections

| GPIO | Function | Connects to |
|------|----------|-------------|
| GP4  | I2C0 SDA | OLED SDA |
| GP5  | I2C0 SCL | OLED SCL |
| GP14 | Button A input (pull-up) | Switch → GND |
| GP15 | Button B input (pull-up) | Switch → GND |
| GP25 | Onboard LED output | Built-in LED |
| VBUS | 5 V power | OLED VCC (if 3.3–5 V tolerant) |
| 3V3  | 3.3 V power | OLED VCC (preferred for 3.3 V panels) |
| GND  | Ground | OLED GND, button common |

### OLED wiring diagram

```
Pico                  SSD1306 OLED
────────────          ────────────
3V3  ────────────────  VCC
GND  ────────────────  GND
GP4  ────────────────  SDA
GP5  ────────────────  SCL
```

No external pull-up resistors are needed on SDA/SCL — the RP2040's internal
pull-ups are enabled by the `reconfigure()` call in `display::init()`.

### Button wiring diagram

```
Pico                  Button
────────────          ──────
GP14 ─────────────── one terminal
GND  ─────────────── other terminal
```

Same for GP15/Button B. The internal pull-up holds the pin high when the button is
open, and the button pulls it to GND when pressed.

### USB serial — no extra wiring

```
Pico native micro-USB  ──────────────────────►  Computer USB port
                         (the only cable needed)
```

The USB D+ and D- lines are built into the micro-USB connector on the Pico board.
No GPIO pins, no breadboard, no adapter.

---

## 10. Python Test Script

`tools/send_serial.py` is a host-side utility for sending test messages to the Pico
over the USB CDC port.

### Auto-detection

The script first searches for a port whose USB VID matches `0x2E8A` (Raspberry Pi /
Pico). If none is found it falls back to the first `/dev/ttyACM*` or
`/dev/cu.usbmodem*` glob match. The Pico must be plugged in normally (NOT holding
BOOTSEL) so it is running your firmware and has enumerated as a CDC device.

### Incrementing counter

Every message has a counter suffix appended so you can see on the OLED that each
send is a new message:

```python
suffix = f" {counter}"
base   = args.message[: MAX_CHARS - len(suffix)]   # truncate base to fit
message = base + suffix                             # e.g. "Hello Pico! 1"
```

The total length never exceeds 21 characters (the OLED row capacity).

### Usage examples

```bash
# List all serial ports (useful for debugging)
python3 tools/send_serial.py --list

# Auto-detect Pico and send once
python3 tools/send_serial.py

# Send a custom message once
python3 tools/send_serial.py --message "Temp: 23C"

# Keep sending every 30 seconds (Ctrl+C to stop)
python3 tools/send_serial.py --loop

# Explicit port
python3 tools/send_serial.py --port /dev/ttyACM0 --loop
```

### What you observe

1. Message sent from PC → appears on OLED row 0 immediately.
2. LED on the Pico flashes 3 times — visual confirmation Core 0 was notified.
3. OLED row 1 continues to show the last button that was pressed.

---

## 11. Data Flow End-to-End

### USB message received

```
PC terminal / Python script
        │  USB CDC (micro-USB cable, no adapter)
        ▼
RP2040 USB peripheral (hardware)
        │  usb_serial::poll() returns true
        ▼
Core 1 reads bytes with usb_serial::read()
        │  copies payload into uart_line[21]
        ▼
display::update() redraws OLED row 0
        │  SIO FIFO write: UART_MSG_RECEIVED
        ▼
Core 0 reads FIFO in main loop
        │
        ▼
LED flashes 3 times (GP25)
```

### Button pressed

```
User presses Button A (GP14 → GND)
        │  Core 0 detects falling edge
        ▼
LED toggles (GP25)
        │  SIO FIFO write: BTN_A_PRESSED
        ▼
Core 1 reads FIFO (vld bit set)
        │
        ▼
btn_line = "Last btn: A          "
display::update() redraws OLED row 1
```

---

## 12. Key Crates and Versions

| Crate | Version | Purpose |
|-------|---------|---------|
| `rp2040-hal` | 0.10 | RP2040 HAL: clocks, GPIO, I2C, USB, multicore, FIFO |
| `rp2040-boot2` | 0.3 | 256-byte second-stage bootloader blob (QSPI flash init) |
| `cortex-m` | 0.7 | `asm::delay`, `asm::nop`, `asm::sev`, `asm::wfi` |
| `cortex-m-rt` | 0.7 | `#[entry]`, reset vector, `link.x` linker script |
| `panic-halt` | 0.2 | `panic = "abort"` compatible panic handler |
| `embedded-hal` | 1.0 | `OutputPin`, `InputPin` traits |
| `usb-device` | 0.3 | USB device framework (enumeration, descriptors) |
| `usbd-serial` | 0.2 | CDC ACM (virtual serial port) class |
| `ssd1306` | 0.9 | SSD1306 OLED driver in buffered graphics mode |
| `embedded-graphics` | 0.8 | Text rendering, `MonoTextStyle`, `FONT_6X10` |

### Cargo features used

```toml
[dependencies.rp2040-hal]
version = "0.10"
features = ["rt", "critical-section-impl"]
```

- `rt`: enables the reset handler and vector table expected by `cortex-m-rt`.
- `critical-section-impl`: provides the `critical_section::Impl` needed by crates
  that use `critical-section` internally (e.g. `usb-device`). Only one crate in the
  dependency tree may provide this implementation.

### Build configuration (.cargo/config.toml)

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

- `thumbv6m-none-eabi`: the Cortex-M0+ bare-metal target.
- `elf2uf2-rs -d`: converts the ELF output to UF2 and copies it to the Pico in
  BOOTSEL mode automatically when you run `cargo run --release`.
- `-Tlink.x`: uses `cortex-m-rt`'s linker script, which includes `memory.x`.
- `--nmagic`: disables page-alignment of segments in the ELF, reducing flash usage.
