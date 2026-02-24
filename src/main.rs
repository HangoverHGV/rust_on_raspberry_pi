#![no_std]
#![no_main]

mod usb_serial;

use cortex_m_rt::entry;
use embedded_hal::digital::OutputPin;
use panic_halt as _;
use rp2040_hal::{
    clocks::{Clock, init_clocks_and_plls},
    pac,
    sio::Sio,
    watchdog::Watchdog,
};

#[unsafe(link_section = ".boot2")]
#[used]
pub static BOOT2: [u8; 256] = rp2040_boot2::BOOT_LOADER_GENERIC_03H;

const XTAL_FREQ_HZ: u32 = 12_000_000;

// How many CPU cycles between the periodic "heartbeat" prints (~5 s at 125 MHz).
// 125_000_000 * 5 = 625_000_000 — fits in u32 (max ~4.29 × 10⁹).
const HEARTBEAT_CYCLES: u32 = 125_000_000 / 10 * 50; // 5 s

// Small delay between USB polls so we do not burn cycles completely (~8 µs).
const POLL_CYCLES: u32 = 1_000;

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
    let mut led = pins.gpio25.into_push_pull_output();
    let mut led_on = false;

    let (mut usb_dev, mut serial) = usb_serial::init(
        dp.USBCTRL_REGS,
        dp.USBCTRL_DPRAM,
        clocks.usb_clock,
        &mut dp.RESETS,
    );

    // Line-accumulation buffer: collect bytes until '\n' or buffer full.
    let mut line_buf = [0u8; 64];
    let mut line_len: usize = 0;

    // Heartbeat counter.
    let mut elapsed: u32 = 0;
    let mut heartbeat_count: u32 = 0;

    // Whether we have sent the welcome banner yet.
    // We wait until the USB device is configured (host has opened the port)
    // so the message is not lost before the terminal is ready.
    let mut welcomed = false;

    loop {
        // ── USB polling ──────────────────────────────────────────────────
        let has_data = usb_serial::poll(&mut usb_dev, &mut serial);

        // Send welcome banner the first time the host opens the port.
        if !welcomed && usb_dev.state() == usb_device::device::UsbDeviceState::Configured {
            welcomed = true;
            usb_serial::write_str(&mut serial, "=== Pico Serial IO ===\r\n");
            usb_serial::write_str(&mut serial, "Commands: help, ping, status, led\r\n");
            usb_serial::write_str(&mut serial, "> ");
        }

        // ── Read incoming bytes ──────────────────────────────────────────
        if has_data {
            let mut buf = [0u8; 64];
            let n = usb_serial::read(&mut serial, &mut buf);

            for &byte in &buf[..n] {
                // Echo the character back so the user sees what they type.
                usb_serial::write(&mut serial, &[byte]);

                match byte {
                    // Carriage return or newline → process the line.
                    b'\r' | b'\n' => {
                        usb_serial::write_str(&mut serial, "\r\n");

                        if line_len > 0 {
                            // Print the echoed line with a prefix.
                            usb_serial::write_str(&mut serial, "You sent: ");
                            usb_serial::write(&mut serial, &line_buf[..line_len]);
                            usb_serial::write_str(&mut serial, "\r\n");

                            // React to known commands.
                            match &line_buf[..line_len] {
                                b"help" => {
                                    usb_serial::write_str(
                                        &mut serial,
                                        "Commands: help, ping, status, led\r\n",
                                    );
                                }
                                b"ping" => {
                                    usb_serial::write_str(&mut serial, "pong\r\n");
                                }
                                b"status" => {
                                    usb_serial::write_str(
                                        &mut serial,
                                        "OK — running on RP2040\r\n",
                                    );
                                }
                                b"led" => {
                                    led_on = !led_on;
                                    if led_on {
                                        led.set_high().unwrap();
                                        usb_serial::write_str(&mut serial, "LED on\r\n");
                                    } else {
                                        led.set_low().unwrap();
                                        usb_serial::write_str(&mut serial, "LED off\r\n");
                                    }
                                }
                                _ => {
                                    usb_serial::write_str(
                                        &mut serial,
                                        "Unknown command. Type 'help'.\r\n",
                                    );
                                }
                            }

                            line_len = 0;
                        }

                        usb_serial::write_str(&mut serial, "> ");
                    }

                    // Backspace — remove last character from buffer.
                    0x08 | 0x7F => {
                        if line_len > 0 {
                            line_len -= 1;
                            // Move cursor back, overwrite with space, move back again.
                            usb_serial::write_str(&mut serial, "\x08 \x08");
                        }
                    }

                    // Printable ASCII — accumulate into line buffer.
                    0x20..=0x7E => {
                        if line_len < line_buf.len() {
                            line_buf[line_len] = byte;
                            line_len += 1;
                        }
                    }

                    // Ignore everything else (control codes, non-ASCII).
                    _ => {}
                }
            }
        }

        // ── Heartbeat print every ~5 seconds ────────────────────────────
        cortex_m::asm::delay(POLL_CYCLES);
        elapsed = elapsed.saturating_add(POLL_CYCLES);

        if elapsed >= HEARTBEAT_CYCLES {
            elapsed = 0;
            heartbeat_count += 1;
            if welcomed {
                usb_serial::write_str(&mut serial, "\r\n[heartbeat ");
                // Print the counter as decimal without std or alloc.
                let mut n = heartbeat_count;
                let mut digits = [0u8; 10];
                let mut d = 0;
                loop {
                    digits[d] = b'0' + (n % 10) as u8;
                    n /= 10;
                    d += 1;
                    if n == 0 {
                        break;
                    }
                }
                // digits are in reverse order — write them back-to-front.
                for i in (0..d).rev() {
                    usb_serial::write(&mut serial, &[digits[i]]);
                }
                usb_serial::write_str(&mut serial, "]\r\n> ");
            }
        }
    }
}
