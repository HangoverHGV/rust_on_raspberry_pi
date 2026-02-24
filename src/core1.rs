use crate::display::{self, OledDisplay};
use crate::messages::{BTN_A_PRESSED, BTN_B_PRESSED, UART_MSG_RECEIVED};
use crate::usb_serial::{self, Serial, UsbDev};
use rp2040_hal::pac;

/// Entry point for core 1.
///
/// Row 1 — live serial message (Button A toggles hide/show)
/// Row 2 — last button pressed
/// Row 3 — saved serial message (Button B snapshots the current serial line)
pub fn task(
    mut usb_dev: UsbDev<'static>,
    mut serial: Serial<'static>,
    mut display: OledDisplay,
    sys_freq: u32,
) -> ! {
    let sio = unsafe { &*pac::SIO::ptr() };

    // 25 chars max at FONT_5X8 on a 128 px wide screen (⌊128/5⌋ = 25)
    let mut serial_line: [u8; 25] = *b"Waiting for data...      ";
    let mut btn_line:    [u8; 25] = *b"Last btn: none           ";
    let mut saved_line:  [u8; 25] = *b"Saved: none              ";
    let mut serial_line_visible = true;

    display::update(
        &mut display,
        core::str::from_utf8(&serial_line).unwrap_or(""),
        core::str::from_utf8(&btn_line).unwrap_or(""),
        core::str::from_utf8(&saved_line).unwrap_or(""),
    );

    let mut buf = [0u8; 64];

    const POLL_CYCLES: u32 = 1_000; // poll USB every ~8 µs
    let ticks_per_30s: u32 = sys_freq / 1000 * 30_000;
    let mut elapsed: u32 = 0;

    loop {
        // Keep USB alive — must be called as often as possible
        if usb_serial::poll(&mut usb_dev, &mut serial) {
            let n = usb_serial::read(&mut serial, &mut buf);
            if n > 0 {
                serial_line = *b"                         ";
                let len = n.min(25);
                serial_line[..len].copy_from_slice(&buf[..len]);

                display::update(
                    &mut display,
                    if serial_line_visible { core::str::from_utf8(&serial_line).unwrap_or("<utf8 err>") } else { "" },
                    core::str::from_utf8(&btn_line).unwrap_or(""),
                    core::str::from_utf8(&saved_line).unwrap_or(""),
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
            match msg {
                BTN_A_PRESSED => {
                    // Toggle row 1 (serial line) visibility
                    serial_line_visible = !serial_line_visible;
                    btn_line = *b"Last btn: A              ";
                    display::update(
                        &mut display,
                        if serial_line_visible { core::str::from_utf8(&serial_line).unwrap_or("") } else { "" },
                        core::str::from_utf8(&btn_line).unwrap_or(""),
                        core::str::from_utf8(&saved_line).unwrap_or(""),
                    );
                }
                BTN_B_PRESSED => {
                    // Snapshot current serial line into row 3
                    saved_line = *b"                         ";
                    saved_line[..7].copy_from_slice(b"Saved: ");
                    let content_len = serial_line.iter().rposition(|&b| b != b' ')
                        .map(|i| i + 1)
                        .unwrap_or(0)
                        .min(18);
                    saved_line[7..7 + content_len].copy_from_slice(&serial_line[..content_len]);

                    btn_line = *b"Last btn: B              ";
                    display::update(
                        &mut display,
                        if serial_line_visible { core::str::from_utf8(&serial_line).unwrap_or("") } else { "" },
                        core::str::from_utf8(&btn_line).unwrap_or(""),
                        core::str::from_utf8(&saved_line).unwrap_or(""),
                    );
                }
                _ => {}
            }
        }

        cortex_m::asm::delay(POLL_CYCLES);
        elapsed = elapsed.saturating_add(POLL_CYCLES);

        if elapsed >= ticks_per_30s {
            elapsed = 0;
        }
    }
}
