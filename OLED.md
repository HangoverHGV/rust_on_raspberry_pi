# I2C OLED Display on Raspberry Pi Pico

This document explains how to wire an I2C OLED display to the Raspberry Pi Pico and drive it from bare-metal Rust, covering every decision made in the code and dependencies.

---

## Hardware

### What display

The most common cheap OLED module is based on the **SSD1306** controller chip, made by Solomon Systech. It comes in two sizes:

- **128×64 pixels** — the most common, usually 0.96"
- **128×32 pixels** — smaller, 0.91"

Both use the same controller and the same driver code. The only thing that changes is `DisplaySize128x64` vs `DisplaySize128x32` in the Rust code.

The display is **monochrome** — each pixel is either on (white/blue/yellow depending on the module) or off. There is no greyscale. Internally it is just a 128×64 = 8192 bit framebuffer stored in the controller's GDDRAM.

### I2C vs SPI

The SSD1306 supports both I2C and SPI. Most cheap modules are wired for I2C only (4 pins). SPI is faster but needs more wires. For a static display showing text, I2C at 400 kHz is more than fast enough.

I2C uses only two signal wires:
- **SDA** — Serial Data (bidirectional)
- **SCL** — Serial Clock (always driven by the master, i.e. the Pico)

---

## Wiring

```
OLED module     Pico pin
-----------     --------
VCC        →    3V3      (pin 36)
GND        →    GND      (pin 38)
SDA        →    GP4      (pin 6)
SCL        →    GP5      (pin 7)
```

### Why GP4 and GP5

The RP2040 has two I2C hardware peripherals: **I2C0** and **I2C1**. Each can be routed to several pin pairs via the GPIO multiplexer. GP4/GP5 is the most commonly used I2C0 pair and is what most tutorials default to.

Other valid I2C0 pin pairs: GP0/GP1, GP8/GP9, GP12/GP13, GP16/GP17, GP20/GP21.
Other valid I2C1 pin pairs: GP2/GP3, GP6/GP7, GP10/GP11, GP14/GP15, GP18/GP19, GP26/GP27.

You must use a matched SDA/SCL pair for the same peripheral — you cannot mix GP4 (I2C0 SDA) with GP7 (I2C1 SCL).

### Pull-up resistors

I2C is an open-drain bus. Both SDA and SCL need pull-up resistors to VCC. Most cheap OLED modules have 4.7 kΩ pull-ups built onto the PCB, so you typically do not need to add external ones. If your display doesn't respond, check whether the module has them — look for small resistors near the I2C pins labeled R1/R2 or similar.

The `rp2040-hal` I2C driver enables the RP2040's internal weak pull-ups automatically, but they are around 50–80 kΩ, which is too weak for reliable communication beyond very short wires. The module's onboard resistors are much better.

---

## I2C address

The SSD1306 responds to one of two 7-bit I2C addresses:

- **0x3C** (default on most modules — SA0 pin tied to GND)
- **0x3D** (SA0 pin tied to VCC — some modules have a solder bridge to select this)

The `ssd1306` driver defaults to `0x3C` via `I2CDisplayInterface::new(i2c)`.

If your display does not respond, try:

```rust
let interface = I2CDisplayInterface::new_alternate_address(i2c);
```

This uses `0x3D` instead.

---

## Dependencies added

### `ssd1306 = "0.9"`

The SSD1306 driver crate. It handles:
- Sending the initialization command sequence to the controller over I2C
- Managing the in-RAM framebuffer (in buffered graphics mode)
- Flushing the framebuffer to the controller's GDDRAM over I2C

It implements the `embedded-graphics` `DrawTarget` trait, which means any shape or text from `embedded-graphics` can be drawn to it directly.

### `embedded-graphics = "0.8"`

A 2D graphics library designed for embedded targets with no heap. It provides:
- Fonts (bitmap, monospace)
- Primitives (lines, rectangles, circles, triangles)
- Images
- Text rendering

It works by defining a `DrawTarget` trait. Anything that implements `DrawTarget` (like the SSD1306 driver) can receive drawing commands. `embedded-graphics` itself does not know or care what the output device is — it just calls `draw_pixel` on the target.

---

## Code walkthrough — line by line

### Imports

```rust
use rp2040_hal::{
    clocks::init_clocks_and_plls,
    fugit::RateExtU32,      // provides .kHz() method on integers
    i2c::I2C,               // the I2C hardware driver
    pac,
    sio::Sio,
    watchdog::Watchdog,
};
```

`fugit` is a units-of-measurement library for embedded clocks and frequencies. `RateExtU32` provides extension methods so you can write `400u32.kHz()` instead of a raw number, making the intent clear and type-safe. It is re-exported through `rp2040_hal::fugit`.

```rust
use embedded_graphics::{
    mono_font::{ascii::FONT_6X10, MonoTextStyleBuilder},
    pixelcolor::BinaryColor,
    prelude::*,
    text::{Baseline, Text},
};
use ssd1306::{prelude::*, I2CDisplayInterface, Ssd1306};
```

- `FONT_6X10` — a built-in 6×10 pixel monospace bitmap font. Each character is 6 pixels wide and 10 pixels tall. Other fonts available in `embedded_graphics::mono_font::ascii::*` include `FONT_5X8`, `FONT_8X13`, `FONT_9X15`, `FONT_10X20`, and others.
- `MonoTextStyleBuilder` — a builder pattern struct for configuring how text looks (font, color, background color).
- `BinaryColor` — the color type for monochrome displays. `BinaryColor::On` = lit pixel, `BinaryColor::Off` = dark pixel.
- `prelude::*` from both crates pulls in common traits needed for the API to work (like `DrawTarget`, `Drawable`, `Point`, `Size`).

---

### I2C initialization

```rust
let i2c = I2C::i2c0(
    dp.I2C0,               // the I2C0 hardware peripheral
    pins.gpio4.reconfigure(),  // SDA pin
    pins.gpio5.reconfigure(),  // SCL pin
    400u32.kHz(),          // bus speed: 400 kHz (fast mode)
    &mut dp.RESETS,        // needed to bring the peripheral out of reset
    &clocks.system_clock,  // needed to calculate clock dividers
);
```

`reconfigure()` switches the GPIO pins from their default function (general-purpose I/O) to the I2C alternate function. The RP2040 GPIO multiplexer routes the I2C0 peripheral's SDA and SCL signals out through GP4 and GP5 respectively.

`400u32.kHz()` is "fast mode" I2C. Standard mode is 100 kHz. For a display that just shows static text, 100 kHz works fine too. Fast mode just means the initialization and flush complete sooner after power-on.

The driver uses the system clock frequency to calculate what clock divider to program into the I2C peripheral so it produces the requested bus frequency.

---

### Display initialization

```rust
let interface = I2CDisplayInterface::new(i2c);
```

This wraps the I2C bus in the `ssd1306` interface type. The SSD1306 I2C protocol requires that every transaction begins with a control byte indicating whether the following bytes are commands or data. `I2CDisplayInterface` handles this automatically.

```rust
let mut display = Ssd1306::new(interface, DisplaySize128x64, DisplayRotation::Rotate0)
    .into_buffered_graphics_mode();
```

- `DisplaySize128x64` — tells the driver the physical pixel dimensions. Change to `DisplaySize128x32` for a 128×32 module.
- `DisplayRotation::Rotate0` — no rotation. `Rotate90`, `Rotate180`, `Rotate270` are also available. Rotation is done in software by remapping pixel coordinates before writing to the framebuffer.
- `.into_buffered_graphics_mode()` — switches the driver into the mode where drawing commands go into a RAM buffer on the Pico (1024 bytes = 128×64÷8). Nothing is sent over I2C until you call `flush()`. The alternative is `into_terminal_mode()` which sends each character directly to the controller, but is less flexible.

```rust
display.init().unwrap();
```

Sends the SSD1306 initialization command sequence over I2C. This includes: turning the display off, setting the memory addressing mode, configuring the column/row offsets, setting the contrast, enabling the charge pump (needed for the internal display voltage), and turning the display on. All of this is baked into the `ssd1306` crate — you do not need to know the individual commands.

---

### Drawing text

```rust
let text_style = MonoTextStyleBuilder::new()
    .font(&FONT_6X10)
    .text_color(BinaryColor::On)
    .build();
```

Builds an immutable style descriptor. `BinaryColor::On` means lit pixels for the text foreground. No `.background_color()` call means the background is transparent (pixels not part of the glyph are left as-is in the framebuffer).

```rust
Text::with_baseline("Hello, Pico!", Point::new(0, 0), text_style, Baseline::Top)
    .draw(&mut display)
    .unwrap();
```

- `Point::new(0, 0)` — top-left corner of the display. X increases right, Y increases down.
- `Baseline::Top` — the Y coordinate is the top of the character cell. Other options: `Baseline::Alphabetic` (the text baseline, below descenders), `Baseline::Middle`, `Baseline::Bottom`.
- `.draw(&mut display)` — iterates over every pixel in the text glyphs and calls `draw_pixel` on the display's framebuffer. Nothing goes over I2C yet.

```rust
Text::with_baseline("Rust on RP2040", Point::new(0, 16), text_style, Baseline::Top)
    .draw(&mut display)
    .unwrap();
```

Second line at Y=16. With `FONT_6X10`, each character is 10 pixels tall plus typically 2 pixels of spacing, so 16 pixels between lines gives a clean result. If you use a taller font, increase this spacing accordingly.

---

### Flushing to the display

```rust
display.flush().unwrap();
```

This is the only point where data is actually transmitted over I2C. It sends the full 1024-byte framebuffer (128×64 pixels ÷ 8 bits per byte) to the SSD1306's GDDRAM in one I2C transaction. At 400 kHz, this takes roughly 20 ms.

If you forget to call `flush()`, the display stays blank even though the drawing commands ran.

---

### Idle loop

```rust
loop {
    cortex_m::asm::wfi();
}
```

`wfi` = "Wait For Interrupt". This instruction halts the CPU clock until an interrupt fires, consuming nearly zero power. Since the display now holds its own image (it has its own framebuffer in GDDRAM), the Pico does not need to do anything else. `wfi` is far better than a busy `loop {}` which would burn power for no reason.

---

## Coordinate system

```
(0,0) ──────────────────── (127,0)
  │                              │
  │   128 × 64 pixel grid        │
  │                              │
(0,63) ─────────────────── (127,63)
```

Origin is top-left. X increases to the right, Y increases downward. This is the standard for most display libraries.

With `FONT_6X10`, the 128-pixel wide screen fits **21 characters per line** (128 ÷ 6 = 21.3). With 10px tall characters and 6px line spacing, a 64px tall screen fits about **4–5 lines** of text.

---

## Troubleshooting

**Display stays blank after flashing:**
- Make sure `display.init().unwrap()` and `display.flush().unwrap()` are both called
- Check wiring — especially that SDA and SCL are not swapped
- Try `I2CDisplayInterface::new_alternate_address(i2c)` for address `0x3D`

**Panic / unwrap failure at runtime:**
Since `panic_halt` is used, a panic halts the CPU silently. If the Pico appears to freeze immediately, the I2C transaction failed — most likely because the display is not responding at the expected address, or the wiring is wrong. You can add a debug LED blink before and after `display.init()` to locate where it stops.

**128×32 display shows nothing or garbled output:**
Change `DisplaySize128x64` to `DisplaySize128x32`. The memory layout in GDDRAM differs between the two sizes; using the wrong size causes incorrect page addressing.

**Text appears upside down:**
Change `DisplayRotation::Rotate0` to `DisplayRotation::Rotate180`.
