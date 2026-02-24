use embedded_graphics::{
    mono_font::{ascii::FONT_5X8, MonoTextStyleBuilder},
    pixelcolor::BinaryColor,
    prelude::*,
    text::{Baseline, Text},
};
use rp2040_hal::{fugit::RateExtU32, i2c::I2C, pac};
use ssd1306::{mode::BufferedGraphicsMode, prelude::*, I2CDisplayInterface, Ssd1306};

// Concrete display type alias to avoid repeating the full generic chain everywhere.
// I2C0 on GP4 (SDA) / GP5 (SCL), 128×32 panel.
pub type OledDisplay = Ssd1306<
    I2CInterface<
        I2C<
            pac::I2C0,
            (
                rp2040_hal::gpio::Pin<
                    rp2040_hal::gpio::bank0::Gpio4,
                    rp2040_hal::gpio::FunctionI2C,
                    rp2040_hal::gpio::PullUp,
                >,
                rp2040_hal::gpio::Pin<
                    rp2040_hal::gpio::bank0::Gpio5,
                    rp2040_hal::gpio::FunctionI2C,
                    rp2040_hal::gpio::PullUp,
                >,
            ),
        >,
    >,
    DisplaySize128x32,
    BufferedGraphicsMode<DisplaySize128x32>,
>;

/// Initialise I2C0 and the SSD1306 and return a ready-to-draw display.
pub fn init(
    i2c0: pac::I2C0,
    sda: rp2040_hal::gpio::Pin<
        rp2040_hal::gpio::bank0::Gpio4,
        rp2040_hal::gpio::FunctionNull,
        rp2040_hal::gpio::PullDown,
    >,
    scl: rp2040_hal::gpio::Pin<
        rp2040_hal::gpio::bank0::Gpio5,
        rp2040_hal::gpio::FunctionNull,
        rp2040_hal::gpio::PullDown,
    >,
    resets: &mut pac::RESETS,
    sys_clock: &rp2040_hal::clocks::SystemClock,
) -> OledDisplay {
    let i2c = I2C::i2c0(
        i2c0,
        sda.reconfigure(),
        scl.reconfigure(),
        400u32.kHz(),
        resets,
        sys_clock,
    );

    let interface = I2CDisplayInterface::new(i2c);
    let mut display =
        Ssd1306::new(interface, DisplaySize128x32, DisplayRotation::Rotate0)
            .into_buffered_graphics_mode();
    display.init().unwrap();
    display
}

/// Render three text rows on the 128×32 OLED and flush.
///
/// FONT_5X8: 8 px tall, rows at Y=0 / Y=10 / Y=20 fit within 32 px.
/// Each row holds up to 25 characters (⌊128 / 5⌋).
///
/// - `row0`: Y= 0 — live serial message
/// - `row1`: Y=10 — last button pressed (hidden when empty string passed)
/// - `row2`: Y=20 — saved serial message (Button B snapshot)
pub fn update(display: &mut OledDisplay, row0: &str, row1: &str, row2: &str) {
    display.clear_buffer();

    let style = MonoTextStyleBuilder::new()
        .font(&FONT_5X8)
        .text_color(BinaryColor::On)
        .build();

    Text::with_baseline(row0, Point::new(0, 0),  style, Baseline::Top).draw(display).unwrap();
    Text::with_baseline(row1, Point::new(0, 10), style, Baseline::Top).draw(display).unwrap();
    Text::with_baseline(row2, Point::new(0, 20), style, Baseline::Top).draw(display).unwrap();

    display.flush().unwrap();
}
