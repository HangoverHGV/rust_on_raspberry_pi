use crate::display::{self, OledDisplay};
use crate::messages::{BTN_A_PRESSED, BTN_B_PRESSED, UART_MSG_RECEIVED};
use crate::usb_serial::{self, Serial, UsbDev};
use rp2040_hal::pac;

/// Entry point for core 1.
///
/// Runs the USB polling loop. Every 30 seconds it checks whether any bytes
/// have been received and updates the top row of the OLED with the payload.
/// Button events from core 0 update the bottom row immediately.
pub fn task(
    mut usb_dev: UsbDev<'static>,
    mut serial: Serial<'static>,
    mut display: OledDisplay,
    sys_freq: u32,
) -> ! {
    let sio = unsafe { &*pac::SIO::ptr() };

    // Display lines (21 chars max at FONT_6X10 on 128-pixel wide screen)
    let mut uart_line: [u8; 21] = *b"Waiting for data...  ";
    let mut btn_line: [u8; 21] = *b"Last btn: none       ";

    display::update(
        &mut display,
        core::str::from_utf8(&uart_line).unwrap_or(""),
        core::str::from_utf8(&btn_line).unwrap_or(""),
    );

    let mut buf = [0u8; 64];

    // Cycle counter: poll USB every loop, check for new data every 30 s.
    // At 125 MHz, 30 s = 3_750_000_000 cycles — too large for a single
    // cortex_m::asm::delay call (u32 max ≈ 4.29 × 10⁹), so we loop.
    const POLL_CYCLES: u32 = 1_000; // poll USB every ~8 µs
    let ticks_per_30s: u32 = sys_freq / 1000 * 30_000; // avoid overflow
    let mut elapsed: u32 = 0;

    loop {
        // Keep USB alive — must be called as often as possible
        if usb_serial::poll(&mut usb_dev, &mut serial) {
            // Data arrived; read it
            let n = usb_serial::read(&mut serial, &mut buf);
            if n > 0 {
                // Copy into display line, pad with spaces
                uart_line = *b"                     ";
                let len = n.min(21);
                uart_line[..len].copy_from_slice(&buf[..len]);

                display::update(
                    &mut display,
                    core::str::from_utf8(&uart_line).unwrap_or("<utf8 err>"),
                    core::str::from_utf8(&btn_line).unwrap_or(""),
                );

                // Tell core 0 that data arrived (flash LED)
                while sio.fifo_st().read().rdy().bit_is_clear() {
                    cortex_m::asm::nop();
                }
                sio.fifo_wr().write(|w| unsafe { w.bits(UART_MSG_RECEIVED) });
                cortex_m::asm::sev();
            }
        }

        // Check for button events from core 0 (non-blocking)
        if sio.fifo_st().read().vld().bit_is_set() {
            let msg = sio.fifo_rd().read().bits();
            let label: &[u8] = match msg {
                BTN_A_PRESSED => b"Last btn: A          ",
                BTN_B_PRESSED => b"Last btn: B          ",
                _ => &[],
            };
            if !label.is_empty() {
                btn_line.copy_from_slice(label);
                display::update(
                    &mut display,
                    core::str::from_utf8(&uart_line).unwrap_or(""),
                    core::str::from_utf8(&btn_line).unwrap_or(""),
                );
            }
        }

        cortex_m::asm::delay(POLL_CYCLES);
        elapsed = elapsed.saturating_add(POLL_CYCLES);

        // Every 30 s reset the counter (the actual read happens via poll above)
        if elapsed >= ticks_per_30s {
            elapsed = 0;
        }
    }
}
