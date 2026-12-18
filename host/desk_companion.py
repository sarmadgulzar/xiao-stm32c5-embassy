#!/usr/bin/env -S uv run --script
# /// script
# requires-python = ">=3.10"
# dependencies = ["pyserial>=3.5", "psutil>=5.9"]
# ///
"""Feed the XIAO desk companion (crates/25-desk-companion) from a Mac.

Finds the board by its USB product name, then sends a few plain-text lines
about once a second: the time, CPU and memory use, the battery, and what
Music or Spotify is playing. Reconnects by itself if the board is
unplugged or reset.

    uv run host/desk_companion.py

The first time it reads Music or Spotify, macOS asks whether your terminal
may control that app; allow it, or the "Now playing" page stays empty.
"""

import subprocess
import sys
import threading
import time
import unicodedata

import psutil
import serial
from serial.tools import list_ports

PRODUCT = "XIAO STM32C5 desk companion"

# Seconds between updates. Asking Music/Spotify goes through AppleScript,
# which is slower (and can wait on a permission dialog), so a separate
# thread does that, less often.
TICK = 1.0
SONG_EVERY = 2.0

# Apps to ask about, in order of preference when both are playing
PLAYERS = ["Spotify", "Music"]


def find_board():
    """The serial device of the board, or None if it isn't plugged in"""
    for port in list_ports.comports():
        if port.product == PRODUCT:
            return port.device
    return None


def ascii_only(text):
    """The OLED's fonts are ASCII: turn "Beyoncé" into "Beyonce", and drop
    anything with no plain-letter version. "|" separates fields, so swap it."""
    plain = unicodedata.normalize("NFKD", text).encode("ascii", "ignore").decode()
    return plain.replace("|", "/").replace("\n", " ").strip()


def osascript(script):
    """Run AppleScript and return what it printed, or "" if it failed or
    hung. The first time, macOS shows a permission dialog and the script
    waits for it; don't hold up the clock and CPU updates meanwhile."""
    try:
        result = subprocess.run(
            ["osascript", "-e", script],
            check=False,
            capture_output=True,
            text=True,
            timeout=3,
        )
    except subprocess.TimeoutExpired:
        print(
            "AppleScript timed out: is macOS asking for permission to control the app?"
        )
        return ""
    if result.returncode != 0:
        print(f"AppleScript failed: {result.stderr.strip()}")
    return result.stdout.strip()


def running_apps():
    names = set()
    for proc in psutil.process_iter(["name"]):
        names.add(proc.info["name"])
    return names


def now_playing():
    """A "song ..." line for whichever player is playing (or paused)"""
    running = running_apps()
    paused = None
    for app in PLAYERS:
        # Only ask apps that are already running: `tell application` would
        # start one that isn't
        if app not in running:
            continue
        reply = osascript(
            f'tell application "{app}"\n'
            '  if player state is stopped then return ""\n'
            '  return (player state as string) & "|" & (artist of current track)'
            ' & "|" & (name of current track)\n'
            "end tell"
        )
        state, _, rest = reply.partition("|")
        artist, _, title = rest.partition("|")
        line = f"song {state}|{ascii_only(artist)}|{ascii_only(title)}"
        if state == "playing":
            return line
        if state == "paused" and paused is None:
            paused = line
    return paused or "song none"


def battery():
    info = psutil.sensors_battery()
    if info is None:
        return "bat none"
    power = "charging" if info.power_plugged else "battery"
    return f"bat {round(info.percent)} {power}"


# The latest "song ..." line, kept fresh by `watch_music`
song_line = "song none"


def watch_music():
    global song_line
    while True:
        song_line = now_playing()
        time.sleep(SONG_EVERY)


def run(device):
    print(f"Connected to {device}")
    with serial.Serial(device, timeout=1, write_timeout=2) as port:
        psutil.cpu_percent()  # the first reading is always 0; prime it
        while True:
            lines = [
                time.strftime("time %H:%M:%S %a %d %b"),
                f"cpu {round(psutil.cpu_percent())}",
                f"mem {round(psutil.virtual_memory().percent)}",
                battery(),
                song_line,
            ]
            port.write(("\n".join(lines) + "\n").encode("ascii", "replace"))
            time.sleep(TICK)


def main():
    threading.Thread(target=watch_music, daemon=True).start()
    waiting = False
    while True:
        device = find_board()
        if device is None:
            if not waiting:
                print(f'Waiting for "{PRODUCT}" on USB...')
                waiting = True
            time.sleep(2)
            continue
        waiting = False
        try:
            run(device)
        except (serial.SerialException, OSError) as e:
            print(f"Lost the board ({e}); looking again")
            time.sleep(1)


if __name__ == "__main__":
    try:
        main()
    except KeyboardInterrupt:
        sys.exit(0)
