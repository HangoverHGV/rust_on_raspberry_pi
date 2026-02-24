# Serial IO — Raspberry Pi Pico USB CDC Terminal

A bare-metal Rust demo that turns the Pico into an interactive serial terminal
over its native micro-USB cable. No USB-to-serial adapter required.

Branch: `serial-io`

---

## Table of Contents

1. [What it does](#1-what-it-does)
2. [How to connect](#2-how-to-connect)
3. [Commands](#3-commands)
4. [Project structure](#4-project-structure)
5. [How it works](#5-how-it-works)
6. [Module reference — usb_serial.rs](#6-module-reference--usb_serialrs)
7. [Main loop walkthrough](#7-main-loop-walkthrough)
8. [Key constants](#8-key-constants)
9. [Dependencies](#9-dependencies)
10. [Flashing](#10-flashing)

---

## 1. What it does

- Presents itself to the host OS as a **USB CDC ACM virtual serial port** — the
  same technology Arduino uses for its Serial Monitor.
- Prints a **welcome banner** the first time a terminal opens the port.
- **Echoes characters** as you type so input is visible.
- **Backspace** works — removes the last character from the screen and the buffer.
- Processes a **line** when you press Enter and responds to commands.
- Prints a **heartbeat** counter every ~5 seconds so you can tell the Pico is
  alive even when idle.
- The `led` command **toggles the onboard LED** (GP25) and confirms the new state.

---

## 2. How to connect

Plug the Pico in with the normal micro-USB cable (not in BOOTSEL mode — the
firmware must already be running). The OS will enumerate a virtual serial port:

| Platform | Device |
|----------|--------|
| Linux | `/dev/ttyACM0` (or `ttyACM1`, …) |
| macOS | `/dev/cu.usbmodemXXXX` |
| Windows | `COM3` (or `COM4`, …) |

Open it with any serial terminal at **115200 baud**:

```bash
# picocom (recommended — supports typing)
picocom -b 115200 /dev/ttyACM0
# quit with Ctrl+A then Ctrl+X

# minicom
minicom -D /dev/ttyACM0 -b 115200

# screen
screen /dev/ttyACM0 115200
# quit with Ctrl+A then K

# read-only quick check
cat /dev/ttyACM0
```

Once the terminal is open you will see:

```
=== Pico Serial IO ===
Commands: help, ping, status, led
>
```

---

## 3. Commands

Type a command and press **Enter**.

| Command | Effect |
|---------|--------|
| `help` | Lists all available commands |
| `ping` | Replies `pong` |
| `status` | Replies `OK — running on RP2040` |
| `led` | Toggles the onboard LED (GP25) on or off, prints `LED on` / `LED off` |

Any other input replies `Unknown command. Type 'help'.`

### Example session

```
=== Pico Serial IO ===
Commands: help, ping, status, led
> ping
You sent: ping
pong
> led
You sent: led
LED on
> led
You sent: led
LED off
> help
You sent: help
Commands: help, ping, status, led
>
[heartbeat 1]
>
```

---

## 4. Project structure

```
src/
├── main.rs         Hardware init, main loop, command handling
└── usb_serial.rs   USB CDC wrapper (init, poll, read, write)
```

`Cargo.toml` additions vs the `master` branch:

```toml
usb-device  = "0.3"   # USB device framework
usbd-serial = "0.2"   # CDC ACM class (virtual serial port)
```

---

## 5. How it works

### USB CDC — no adapter needed

The RP2040 has a built-in full-speed USB peripheral. `usb-device` + `usbd-serial`
implement the USB CDC ACM class entirely in firmware. The host OS sees a standard
virtual COM port — no driver installation needed on Linux or macOS.

### Polling requirement

The USB stack is **not interrupt-driven** in this implementation. `usb_dev.poll()`
must be called as often as possible — at minimum every 1 ms — or the host will
consider the device unresponsive. The main loop calls it every ~8 µs
(`POLL_CYCLES = 1_000` cycles at 125 MHz).

### Welcome banner timing

The Pico boots and initialises USB before any terminal is open. If the welcome
message were sent immediately it would be lost. Instead, `main` watches
`usb_dev.state()` and only prints the banner the first time the device reaches
`UsbDeviceState::Configured` — which happens when the host opens the port.

### Line accumulation

Bytes are not processed one at a time. Instead they are accumulated into a
64-byte `line_buf`. When `\r` or `\n` arrives the buffer is matched against the
known commands, then cleared for the next line. This allows the user to type
normally and use backspace before pressing Enter.

### Backspace handling

Bytes `0x08` (BS) and `0x7F` (DEL) are both treated as backspace:

1. The buffer length is decremented.
2. Three bytes are sent back to the terminal: `\x08` (move cursor left),
   ` ` (overwrite the character with a space), `\x08` (move cursor left again).

This correctly erases the character visually in any VT100-compatible terminal.

### Heartbeat

A `u32` cycle counter increments by `POLL_CYCLES` each iteration. When it
reaches `HEARTBEAT_CYCLES` (~5 s) it resets and prints `[heartbeat N]`. The
counter `N` is formatted as decimal digits without `std` or `alloc` using a
simple divmod loop that fills a 10-byte stack array in reverse, then writes it
back-to-front.

---

## 6. Module reference — usb_serial.rs

### Types

```rust
pub type Serial<'a> = SerialPort<'a, UsbBus>;
pub type UsbDev<'a> = UsbDevice<'a, UsbBus>;
```

Type aliases so callers do not need to spell out the full generics.

### `init()`

```rust
pub fn init(
    usbctrl_regs: pac::USBCTRL_REGS,
    usbctrl_dpram: pac::USBCTRL_DPRAM,
    usb_clock: UsbClock,
    resets: &mut pac::RESETS,
) -> (UsbDev<'static>, Serial<'static>)
```

Initialises the USB peripheral and returns a `(UsbDevice, SerialPort)` pair.

The `UsbBusAllocator` must be `'static` because both returned types borrow it.
Since there is no heap in `no_std`, it is stored in a `static mut MaybeUninit`
and written exactly once using raw pointer operations (required by Rust
Edition 2024 to avoid creating references to mutable statics):

```rust
static mut USB_BUS: MaybeUninit<UsbBusAllocator<UsbBus>> = MaybeUninit::uninit();

let bus_ref: &'static UsbBusAllocator<UsbBus> = unsafe {
    (&raw mut USB_BUS).write(MaybeUninit::new(UsbBusAllocator::new(bus)));
    (*(&raw const USB_BUS)).assume_init_ref()
};
```

USB descriptor: VID `0x16C0` / PID `0x27DD`, product name `"Serial IO"`,
device class 2 (CDC).

### `poll()`

```rust
pub fn poll<'a>(usb_dev: &mut UsbDev<'a>, serial: &mut Serial<'a>) -> bool
```

Drives the USB state machine. Returns `true` when incoming data is available.
Must be called every loop iteration.

### `read()`

```rust
pub fn read(serial: &mut Serial<'_>, buf: &mut [u8]) -> usize
```

Non-blocking read into `buf`. Returns 0 if nothing is available.

### `write()`

```rust
pub fn write(serial: &mut Serial<'_>, data: &[u8])
```

Writes a byte slice. Loops internally until all bytes are written or an error
occurs (e.g. TX buffer full). Silently discards errors — if no terminal is
connected, writes are dropped.

### `write_str()`

```rust
pub fn write_str(serial: &mut Serial<'_>, s: &str)
```

Convenience wrapper — converts `&str` to bytes and calls `write()`.

---

## 7. Main loop walkthrough

```
loop {
    poll USB
        │
        ├─ first time Configured? → print welcome banner
        │
        ├─ data available?
        │       │
        │       └─ for each byte:
        │               ├─ echo byte back to terminal
        │               ├─ \r or \n  → process line buffer
        │               │       ├─ print "You sent: <line>"
        │               │       ├─ match command → execute
        │               │       └─ clear buffer, print "> "
        │               ├─ BS/DEL   → remove last byte, erase on screen
        │               └─ 0x20-7E  → append to line buffer
        │
        └─ delay ~8 µs, increment elapsed
                │
                └─ elapsed >= 5 s? → print heartbeat, reset counter
}
```

---

## 8. Key constants

| Constant | Value | Meaning |
|----------|-------|---------|
| `XTAL_FREQ_HZ` | `12_000_000` | Crystal frequency on the Pico board |
| `POLL_CYCLES` | `1_000` | CPU cycles between loop iterations (~8 µs at 125 MHz) |
| `HEARTBEAT_CYCLES` | `625_000_000` | CPU cycles between heartbeat prints (~5 s) |

---

## 9. Dependencies

| Crate | Version | Role |
|-------|---------|------|
| `rp2040-hal` | 0.10 | HAL for clocks, GPIO, USB peripheral |
| `rp2040-boot2` | 0.3 | Second-stage bootloader blob |
| `cortex-m` | 0.7 | `asm::delay` |
| `cortex-m-rt` | 0.7 | `#[entry]`, reset vector |
| `panic-halt` | 0.2 | Panic handler for `no_std` |
| `embedded-hal` | 1.0 | `OutputPin` trait for LED control |
| `usb-device` | 0.3 | USB device framework and state machine |
| `usbd-serial` | 0.2 | CDC ACM virtual serial port class |

---

## 10. Flashing

```bash
# Put the Pico in BOOTSEL mode (hold BOOTSEL, plug USB, release)
cargo run --release

# Then open a terminal
picocom -b 115200 /dev/ttyACM0
```

`cargo run` uses `elf2uf2-rs -d` (configured in `.cargo/config.toml`) to
convert the ELF to UF2 and copy it to the Pico automatically.
