#![no_std]
#![no_main]

use cortex_m_rt::entry;
use panic_halt as _;

use rp2040_hal::{
    clocks::init_clocks_and_plls, fugit::RateExtU32, i2c::I2C, pac, sio::Sio, watchdog::Watchdog,
};

use embedded_graphics::{
    mono_font::{MonoTextStyleBuilder, ascii::FONT_6X10},
    pixelcolor::BinaryColor,
    prelude::*,
    text::{Baseline, Text},
};
use ssd1306::{I2CDisplayInterface, Ssd1306, prelude::*};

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
    let pins =
        rp2040_hal::gpio::Pins::new(dp.IO_BANK0, dp.PADS_BANK0, sio.gpio_bank0, &mut dp.RESETS);

    // Configure I2C0 on GP4 (SDA) and GP5 (SCL) at 400 kHz
    let i2c = I2C::i2c0(
        dp.I2C0,
        pins.gpio4.reconfigure(), // SDA
        pins.gpio5.reconfigure(), // SCL
        400u32.kHz(),
        &mut dp.RESETS,
        &clocks.system_clock,
    );

    // Build the SSD1306 display driver
    let interface = I2CDisplayInterface::new(i2c);
    let mut display = Ssd1306::new(interface, DisplaySize128x32, DisplayRotation::Rotate0)
        .into_buffered_graphics_mode();
    display.init().unwrap();

    // Draw text
    let text_style = MonoTextStyleBuilder::new()
        .font(&FONT_6X10)
        .text_color(BinaryColor::On)
        .build();

    Text::with_baseline("Hello, Pico!", Point::new(0, 0), text_style, Baseline::Top)
        .draw(&mut display)
        .unwrap();

    Text::with_baseline(
        "Rust on RP2040",
        Point::new(0, 18),
        text_style,
        Baseline::Top,
    )
    .draw(&mut display)
    .unwrap();

    display.flush().unwrap();

    // Keep running
    loop {
        cortex_m::asm::wfi();
    }
}
