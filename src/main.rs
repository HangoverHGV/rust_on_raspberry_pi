#![no_std]
#![no_main]

mod core1;
mod display;
mod messages;
mod usb_serial;

use cortex_m_rt::entry;
use panic_halt as _;

use rp2040_hal::{
    clocks::{init_clocks_and_plls, Clock},
    multicore::{Multicore, Stack},
    pac,
    sio::Sio,
    watchdog::Watchdog,
};

use embedded_hal::digital::{InputPin, OutputPin};
use messages::{BTN_A_PRESSED, BTN_B_PRESSED, UART_MSG_RECEIVED};

#[unsafe(link_section = ".boot2")]
#[used]
pub static BOOT2: [u8; 256] = rp2040_boot2::BOOT_LOADER_GENERIC_03H;

const XTAL_FREQ_HZ: u32 = 12_000_000;

// ~1 ms at 125 MHz
const DEBOUNCE_CYCLES: u32 = 125_000;

static mut CORE1_STACK: Stack<4096> = Stack::new();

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

    let sys_freq = clocks.system_clock.freq().raw();

    let mut sio = Sio::new(dp.SIO);
    let pins = rp2040_hal::gpio::Pins::new(
        dp.IO_BANK0,
        dp.PADS_BANK0,
        sio.gpio_bank0,
        &mut dp.RESETS,
    );

    // GP25 — onboard LED
    let mut led = pins.gpio25.into_push_pull_output();

    // GP14 / GP15 — buttons (wired to GND, pull-up enabled)
    let mut btn_a = pins.gpio14.into_pull_up_input();
    let mut btn_b = pins.gpio15.into_pull_up_input();

    // OLED on I2C0: GP4 (SDA) / GP5 (SCL)
    let oled = display::init(
        dp.I2C0,
        pins.gpio4,
        pins.gpio5,
        &mut dp.RESETS,
        &clocks.system_clock,
    );

    // USB CDC serial (micro-USB cable)
    let (usb_dev, serial) = usb_serial::init(
        dp.USBCTRL_REGS,
        dp.USBCTRL_DPRAM,
        clocks.usb_clock,
        &mut dp.RESETS,
    );

    // Spawn core 1 — give it the USB serial and OLED
    let mut mc = Multicore::new(&mut dp.PSM, &mut dp.PPB, &mut sio.fifo);
    let cores = mc.cores();
    let core1 = &mut cores[1];
    core1
        .spawn(unsafe { &mut *(&raw mut CORE1_STACK.mem) }, move || {
            core1::task(usb_dev, serial, oled, sys_freq);
        })
        .unwrap();

    // Edge-detection state
    let mut prev_a = false;
    let mut prev_b = false;
    let mut led_on = false;

    loop {
        let a = btn_a.is_low().unwrap();
        let b = btn_b.is_low().unwrap();

        // Button A — toggle LED
        if a && !prev_a {
            led_on = !led_on;
            if led_on {
                led.set_high().unwrap();
            } else {
                led.set_low().unwrap();
            }
            sio.fifo.write(BTN_A_PRESSED);
        }

        // Button B — blink LED twice
        if b && !prev_b {
            for _ in 0..2 {
                led.set_high().unwrap();
                cortex_m::asm::delay(sys_freq / 10);
                led.set_low().unwrap();
                cortex_m::asm::delay(sys_freq / 10);
            }
            if led_on {
                led.set_high().unwrap();
            }
            sio.fifo.write(BTN_B_PRESSED);
        }

        prev_a = a;
        prev_b = b;

        // React to UART/USB notification from core 1 — flash LED 3 times
        if let Some(msg) = sio.fifo.read() {
            if msg == UART_MSG_RECEIVED {
                for _ in 0..3 {
                    led.set_high().unwrap();
                    cortex_m::asm::delay(sys_freq / 20);
                    led.set_low().unwrap();
                    cortex_m::asm::delay(sys_freq / 20);
                }
                if led_on {
                    led.set_high().unwrap();
                }
            }
        }

        cortex_m::asm::delay(DEBOUNCE_CYCLES);
    }
}
