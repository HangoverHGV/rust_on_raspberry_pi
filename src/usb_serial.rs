use core::mem::MaybeUninit;
use rp2040_hal::{clocks::UsbClock, pac, usb::UsbBus};
use usb_device::{
    class_prelude::UsbBusAllocator,
    device::{StringDescriptors, UsbDevice, UsbDeviceBuilder, UsbVidPid},
};
use usbd_serial::SerialPort;

// The allocator must live for 'static because UsbDevice borrows it.
static mut USB_BUS: MaybeUninit<UsbBusAllocator<UsbBus>> = MaybeUninit::uninit();

pub type Serial<'a> = SerialPort<'a, UsbBus>;
pub type UsbDev<'a> = UsbDevice<'a, UsbBus>;

/// Initialise the USB peripheral and return a `(UsbDevice, SerialPort)` pair.
pub fn init(
    usbctrl_regs: pac::USBCTRL_REGS,
    usbctrl_dpram: pac::USBCTRL_DPRAM,
    usb_clock: UsbClock,
    resets: &mut pac::RESETS,
) -> (UsbDev<'static>, Serial<'static>) {
    let bus = UsbBus::new(usbctrl_regs, usbctrl_dpram, usb_clock, true, resets);

    let bus_ref: &'static UsbBusAllocator<UsbBus> = unsafe {
        (&raw mut USB_BUS).write(MaybeUninit::new(UsbBusAllocator::new(bus)));
        (*(&raw const USB_BUS)).assume_init_ref()
    };

    let serial = SerialPort::new(bus_ref);

    let usb_dev = UsbDeviceBuilder::new(bus_ref, UsbVidPid(0x16c0, 0x27dd))
        .strings(&[StringDescriptors::default()
            .manufacturer("Pico Demo")
            .product("Serial IO")
            .serial_number("0001")])
        .unwrap()
        .device_class(2) // CDC
        .build();

    (usb_dev, serial)
}

/// Poll the USB stack. Must be called as often as possible.
/// Returns `true` when data is available to read.
pub fn poll<'a>(usb_dev: &mut UsbDev<'a>, serial: &mut Serial<'a>) -> bool {
    usb_dev.poll(&mut [serial])
}

/// Read up to `buf.len()` bytes. Returns the number of bytes actually read.
pub fn read(serial: &mut Serial<'_>, buf: &mut [u8]) -> usize {
    match serial.read(buf) {
        Ok(n) => n,
        Err(_) => 0,
    }
}

/// Write a byte slice. Silently ignores errors (e.g. no terminal connected).
pub fn write(serial: &mut Serial<'_>, data: &[u8]) {
    let mut offset = 0;
    while offset < data.len() {
        match serial.write(&data[offset..]) {
            Ok(n) => offset += n,
            Err(_) => break,
        }
    }
}

/// Write a string slice as UTF-8 bytes.
pub fn write_str(serial: &mut Serial<'_>, s: &str) {
    write(serial, s.as_bytes());
}
