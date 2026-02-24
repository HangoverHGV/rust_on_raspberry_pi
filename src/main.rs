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
        cortex_m::asm::delay(clocks.system_clock.freq().raw() / 2);
    }
}
