#!/usr/bin/env python3
"""Flash a keyboard's lock LEDs and log each change (Plan 12): a near-instant light source for
timing the camera alone, without the display.

    python3 -I tools/led_flash.py /dev/input/eventN out.csv [--seconds 20] [--period-ms 300]

Writes EV_LED (caps, num, scroll together) + SYN_REPORT to the evdev node (needs write access:
group `input`), and after each write logs `t_present_ns,level` (CLOCK_MONOTONIC ns) — the same
format as `glass-window --flash-log`, so `tools/g2g.py` reads it unchanged. The LEDs' own delay is
one USB HID output report (~1–10 ms). Only the LEDs change, not the lock state; they are left off
at the end (the next lock-key press sets them from the lock state again).
"""

import os
import random
import struct
import sys
import time

EV_SYN, EV_LED = 0x00, 0x11
SYN_REPORT = 0
LEDS = (0x00, 0x01, 0x02)  # LED_NUML, LED_CAPSL, LED_SCROLLL
EVENT = struct.Struct("llHHi")  # struct input_event on 64-bit Linux: timeval, type, code, value


def emit(fd, on):
    buf = b"".join(EVENT.pack(0, 0, EV_LED, code, int(on)) for code in LEDS)
    os.write(fd, buf + EVENT.pack(0, 0, EV_SYN, SYN_REPORT, 0))


def main(argv):
    if len(argv) < 2:
        print(__doc__, file=sys.stderr)
        return 2
    dev, out = argv[0], argv[1]
    seconds = float(argv[argv.index("--seconds") + 1]) if "--seconds" in argv else 20.0
    period = float(argv[argv.index("--period-ms") + 1]) / 1e3 if "--period-ms" in argv else 0.3
    fd = os.open(dev, os.O_WRONLY)
    rng = random.Random(time.monotonic_ns())
    on = False
    try:
        with open(out, "w") as log:
            log.write("t_present_ns,level\n")
            emit(fd, False)
            time.sleep(1.0)
            end = time.monotonic() + seconds
            while time.monotonic() < end:
                on = not on
                emit(fd, on)
                t = time.clock_gettime_ns(time.CLOCK_MONOTONIC)
                log.write(f"{t},{int(on)}\n")
                log.flush()
                time.sleep(period + 0.1 * rng.random())
    finally:
        emit(fd, False)
        os.close(fd)
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
