#!/usr/bin/env python3
"""Hostless QDSP6 CS-Voice (hw:0,3) audio keeper for Cat S22 Flip.

Mainline q6voice-dai exposes CS-Voice as a hostless ALSA PCM (no DMA write/read):
opening playback + capture on hw:0,3 with stop_threshold=boundary and calling
snd_pcm_start() powers up q6voice_start() and links the modem vocoder directly
to PRI_MI2S_RX (earpiece) or QUIN_MI2S_RX (speaker) + TERT_MI2S_TX (mic).

Usage:
  cat-s22flip-voice-audio [earpiece|speaker]
Signals:
  SIGUSR1 -> switch live to earpiece
  SIGUSR2 -> switch live to speaker
  SIGTERM/SIGINT -> stop CS-Voice cleanly and reset voice mixers
"""
import ctypes
import signal
import sys
import time
import subprocess

RUNNING = True
CURRENT_SPEAKER = False


def amixer(name: str, val: str) -> None:
    subprocess.run(
        ["amixer", "-c", "0", "-q", "cset", f"name={name}", val],
        stdout=subprocess.DEVNULL,
        stderr=subprocess.DEVNULL,
    )


def apply_route(speaker: bool) -> None:
    global CURRENT_SPEAKER
    CURRENT_SPEAKER = speaker
    amixer("DEC1 MUX", "ADC1")
    amixer("ADC1 Volume", "8")
    amixer("CS-Voice Capture Mixer TERT_MI2S_TX", "1")
    if speaker:
        amixer("PRI_MI2S_RX Voice Mixer CS-Voice", "0")
        amixer("EAR_S", "ZERO")
        amixer("QUIN_MI2S_RX Voice Mixer CS-Voice", "1")
        amixer("Speaker Playback Volume", "90")
    else:
        amixer("QUIN_MI2S_RX Voice Mixer CS-Voice", "0")
        amixer("RX1 MIX1 INP1", "RX1")
        amixer("RDAC2 MUX", "RX1")
        amixer("RX1 Digital Volume", "88")
        amixer("EAR_S", "Switch")
        amixer("PRI_MI2S_RX Voice Mixer CS-Voice", "1")


def teardown_route() -> None:
    amixer("PRI_MI2S_RX Voice Mixer CS-Voice", "0")
    amixer("QUIN_MI2S_RX Voice Mixer CS-Voice", "0")
    amixer("CS-Voice Capture Mixer TERT_MI2S_TX", "0")
    amixer("EAR_S", "ZERO")


def open_hostless(alsa: ctypes.CDLL, stream: int) -> ctypes.c_void_p:
    h = ctypes.c_void_p()
    if alsa.snd_pcm_open(ctypes.byref(h), b"hw:0,3", stream, 0) < 0:
        return ctypes.c_void_p()
    # SND_PCM_FORMAT_S16_LE = 2, SND_PCM_ACCESS_RW_INTERLEAVED = 3
    if alsa.snd_pcm_set_params(h, 2, 3, 1, 8000, 0, 500000) < 0:
        alsa.snd_pcm_close(h)
        return ctypes.c_void_p()
    sw = ctypes.c_void_p()
    if alsa.snd_pcm_sw_params_malloc(ctypes.byref(sw)) == 0:
        alsa.snd_pcm_sw_params_current(h, sw)
        boundary = ctypes.c_ulong(0)
        alsa.snd_pcm_sw_params_get_boundary(sw, ctypes.byref(boundary))
        alsa.snd_pcm_sw_params_set_stop_threshold(h, sw, boundary)
        alsa.snd_pcm_sw_params_set_start_threshold(h, sw, ctypes.c_ulong(0))
        alsa.snd_pcm_sw_params(h, sw)
        alsa.snd_pcm_sw_params_free(sw)
    alsa.snd_pcm_prepare(h)
    alsa.snd_pcm_start(h)
    return h


def on_stop(_sig, _frame) -> None:
    global RUNNING
    RUNNING = False


def on_earpiece(_sig, _frame) -> None:
    apply_route(False)


def on_speaker(_sig, _frame) -> None:
    apply_route(True)


def main() -> int:
    speaker = len(sys.argv) > 1 and sys.argv[1].lower() == "speaker"
    signal.signal(signal.SIGTERM, on_stop)
    signal.signal(signal.SIGINT, on_stop)
    signal.signal(signal.SIGUSR1, on_earpiece)
    signal.signal(signal.SIGUSR2, on_speaker)

    # Set mixers BEFORE opening hw:0,3 so ASoC finds enabled MI2S backends
    apply_route(speaker)

    alsa = ctypes.CDLL("libasound.so.2")
    p_play = open_hostless(alsa, 0)
    p_cap = open_hostless(alsa, 1)

    try:
        while RUNNING:
            time.sleep(0.25)
    finally:
        if p_play.value:
            alsa.snd_pcm_close(p_play)
        if p_cap.value:
            alsa.snd_pcm_close(p_cap)
        teardown_route()
    return 0


if __name__ == "__main__":
    sys.exit(main())
