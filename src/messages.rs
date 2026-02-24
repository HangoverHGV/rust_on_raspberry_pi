// Inter-core message protocol transmitted over the SIO FIFO.
// The FIFO carries u32 values; these constants define the protocol.

/// Core 0 → Core 1: button A was pressed
pub const BTN_A_PRESSED: u32 = 0x01;

/// Core 0 → Core 1: button B was pressed
pub const BTN_B_PRESSED: u32 = 0x02;

/// Core 1 → Core 0: UART data arrived; the payload bytes are in shared state
pub const UART_MSG_RECEIVED: u32 = 0x10;
