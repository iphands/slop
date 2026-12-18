#!/usr/bin/env python3
"""Render glass-probe's spoken prompts with Piper into models/voice/*.wav (gitignored).

Usage (from glass/, Fedora: `sudo dnf install python3-piper-tts`, NOT the `piper` package):
  python3 -m piper.download_voices --download-dir models/voice en_US-lessac-medium
  cargo build --release -p glass-probe
  target/release/glass-probe --list-phrases | python3 -I tools/make_voice.py models/voice/en_US-lessac-medium.onnx

Reads `name<TAB>text` lines, writes <voice dir>/<name>.wav. glass-probe plays these files and falls
back to espeak-ng for any that is missing. Run again after changing a phrase or to try another voice.
"""
import pathlib
import sys
import wave

from piper import PiperVoice

PAUSE_S = 0.35  # between sentences


def main(model):
    voice = PiperVoice.load(model)
    out = pathlib.Path(model).parent
    n = 0
    for line in sys.stdin:
        name, text = line.rstrip("\n").split("\t")
        chunks = list(voice.synthesize(text))
        assert chunks, f"no audio for {text!r}"
        c = chunks[0]
        gap = bytes(int(c.sample_rate * PAUSE_S) * c.sample_width * c.sample_channels)
        path = out / f"{name}.wav"
        with wave.open(str(path), "wb") as w:
            w.setframerate(c.sample_rate)
            w.setsampwidth(c.sample_width)
            w.setnchannels(c.sample_channels)
            w.writeframes(gap.join(x.audio_int16_bytes for x in chunks))
            secs = w.getnframes() / c.sample_rate
        print(f"{secs:5.1f} s  {path}")
        n += 1
    print(f"{n} phrases")


if __name__ == "__main__":
    if len(sys.argv) != 2:
        sys.exit(__doc__)
    main(sys.argv[1])
