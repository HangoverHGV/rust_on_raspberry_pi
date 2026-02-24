use rp2040_hal::{clocks::UsbClock, pac, usb::UsbBus};
use usb_device::{
    class_prelude::UsbBusAllocator,
    device::{StringDescriptors, UsbDevice, UsbDeviceBuilder, UsbVidPid},
};
use usbd_serial::SerialPort;

// The allocator must live for 'static because UsbDevice borrows it.
// We use a static MaybeUninit to avoid initialising before we have the hardware.
use core::mem::MaybeUninit;
static mut USB_BUS: MaybeUninit<UsbBusAllocator<UsbBus>> = MaybeUninit::uninit();

/// Concrete types so callers do not need to spell out the generics.
pub type Serial<'a> = SerialPort<'a, UsbBus>;
pub type UsbDev<'a> = UsbDevice<'a, UsbBus>;

/// Initialise the USB peripheral and return a `(UsbDevice, SerialPort)` pair.
///
/// The `UsbBusAllocator` is stored in a `static` so both types can borrow it
/// with a `'static` lifetime — required by the USB device framework.
pub fn init(
    usbctrl_regs: pac::USBCTRL_REGS,
    usbctrl_dpram: pac::USBCTRL_DPRAM,
    usb_clock: UsbClock,
    resets: &mut pac::RESETS,
) -> (UsbDev<'static>, Serial<'static>) {
    let bus = UsbBus::new(usbctrl_regs, usbctrl_dpram, usb_clock, true, resets);

    // Write into the static storage and get a 'static reference back.
    let bus_ref: &'static UsbBusAllocator<UsbBus> = unsafe {
        (&raw mut USB_BUS).write(MaybeUninit::new(UsbBusAllocator::new(bus)));
        (*(&raw const USB_BUS)).assume_init_ref()
    };

    let serial = SerialPort::new(bus_ref);

    let usb_dev = UsbDeviceBuilder::new(bus_ref, UsbVidPid(0x16c0, 0x27dd))
        .strings(&[StringDescriptors::default()
            .manufacturer("Pico Demo")
            .product("USB Serial")
            .serial_number("0001")])
        .unwrap()
        .device_class(2) // CDC
        .build();

    (usb_dev, serial)
}

/// Poll the USB stack.
///
/// Must be called as often as possible (every loop iteration on core 1).
/// Returns `true` when data is available to read from `serial`.
pub fn poll<'a>(usb_dev: &mut UsbDev<'a>, serial: &mut Serial<'a>) -> bool {
    usb_dev.poll(&mut [serial])
}

/// Read up to `buf.len()` bytes from the CDC serial port.
///
/// Returns the number of bytes actually read (0 if nothing available).
pub fn read(serial: &mut Serial<'_>, buf: &mut [u8]) -> usize {
    match serial.read(buf) {
        Ok(n) => n,
        Err(_) => 0,
    }
}
