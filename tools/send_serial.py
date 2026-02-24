#!/usr/bin/env python3
"""
send_serial.py — Send text to the Raspberry Pi Pico over the native micro-USB cable.

The Pico appears as a USB CDC serial device (virtual COM port) — no adapter needed.
Whatever you send appears on the top row of the OLED display.
Max 21 characters per message (FONT_6X10 on a 128 px wide screen).

Usage:
    python3 tools/send_serial.py                         # auto-detect port, send once
    python3 tools/send_serial.py --port /dev/ttyACM0    # explicit port
    python3 tools/send_serial.py --message "Temp: 23C"  # custom message
    python3 tools/send_serial.py --loop                  # keep sending every 30 s
    python3 tools/send_serial.py --list                  # list available serial ports

Requirements:
    pip install pyserial

How the Pico shows up:
    Linux   : /dev/ttyACM0  (or ttyACM1, ttyACM2 ...)
    macOS   : /dev/cu.usbmodemXXXX
    Windows : COM3  (or COM4, COM5 ...)

Note: plug the Pico in normally (do NOT hold BOOTSEL).
      If the port is not found, wait a few seconds for the USB stack to enumerate.
"""

import argparse
import glob
import sys
import time

try:
    import serial
    import serial.tools.list_ports
except ImportError:
    print("pyserial not found.  Run:  pip install pyserial")
    sys.exit(1)

BAUD_RATE = 115200
INTERVAL_S = 5  # seconds between sends in loop mode
MAX_CHARS = 21  # OLED top-row capacity at FONT_6X10
DEFAULT_MESSAGE = "Hello Pico!"

# USB vendor ID for Raspberry Pi / Pico (decimal 11914)
PICO_VID = 0x2E8A


def list_ports() -> None:
    ports = list(serial.tools.list_ports.comports())
    if not ports:
        print("No serial ports found.")
        return
    print(f"{'Device':<20}  VID:PID    Description")
    print("-" * 70)
    for p in ports:
        vid_pid = f"{p.vid:04X}:{p.pid:04X}" if p.vid else "    ?    "
        print(f"{p.device:<20}  {vid_pid}   {p.description}")


def find_pico_port() -> str | None:
    """Auto-detect the Pico CDC port by Raspberry Pi vendor ID."""
    for p in serial.tools.list_ports.comports():
        if p.vid == PICO_VID:
            return p.device

    # Fallback: first ttyACM / cu.usbmodem
    for pattern in ("/dev/ttyACM*", "/dev/cu.usbmodem*"):
        matches = sorted(glob.glob(pattern))
        if matches:
            return matches[0]

    return None


def send(port: str, message: str) -> None:
    """Open the CDC port, transmit the message (truncated to MAX_CHARS), close."""
    payload = message[:MAX_CHARS]
    with serial.Serial(port, BAUD_RATE, timeout=2) as ser:
        time.sleep(0.05)  # let the port settle after open
        ser.write(payload.encode("utf-8"))
        ser.flush()
    ts = time.strftime("%H:%M:%S")
    print(f"[{ts}] -> {port}  {len(payload)} bytes: {payload!r}")


def main() -> None:
    ap = argparse.ArgumentParser(
        description="Send text to the Pico OLED over the native USB serial port."
    )
    ap.add_argument("--port", help="Serial port (auto-detected if omitted).")
    ap.add_argument(
        "--message",
        default=DEFAULT_MESSAGE,
        help=f"Message to display, max {MAX_CHARS} chars (default: {DEFAULT_MESSAGE!r}).",
    )
    ap.add_argument(
        "--loop",
        action="store_true",
        help=f"Keep sending every {INTERVAL_S} s instead of sending once.",
    )
    ap.add_argument(
        "--list", action="store_true", help="List available serial ports and exit."
    )
    args = ap.parse_args()

    if args.list:
        list_ports()
        return

    port = args.port or find_pico_port()
    if port is None:
        print("Could not find the Pico.")
        print("  - Make sure it is plugged in normally (not in BOOTSEL mode).")
        print("  - Wait a few seconds for USB enumeration, then retry.")
        print("  - Use --list to see all ports, or --port to specify one.")
        sys.exit(1)

    print(f"Port    : {port}  ({BAUD_RATE} baud)")
    print(f"Message : {args.message!r}")
    if args.loop:
        print(f"Mode    : loop every {INTERVAL_S} s  (Ctrl+C to stop)")
    else:
        print("Mode    : send once")
    print()

    counter = 1
    try:
        while True:
            # Append the counter so every send is visibly different on the OLED.
            # Keep total length within MAX_CHARS (21).
            suffix = f" {counter}"
            base = args.message[: MAX_CHARS - len(suffix)]
            message = base + suffix
            send(port, message)
            counter += 1
            if not args.loop:
                break
            time.sleep(INTERVAL_S)
    except KeyboardInterrupt:
        print("\nStopped.")
    except serial.SerialException as exc:
        print(f"Serial error: {exc}")
        sys.exit(1)


if __name__ == "__main__":
    main()
