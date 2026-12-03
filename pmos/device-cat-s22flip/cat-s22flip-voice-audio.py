#!/usr/bin/env python3
"""Hostless QDSP6 CS-Voice (hw:0,3) audio keeper for Cat S22 Flip.

Mainline q6voice-dai binds rx_port/tx_port in q6cvp_session_create() at
snd_pcm_open() time and keeps the modem vocoder linked to PRI_MI2S_RX (earpiece)
or QUIN_MI2S_RX (AW88194A smart speaker amp) + TERT_MI2S_TX (internal mic).

Switching between earpiece and speaker MUST close hw:0,3, update the voice
mixers, and re-open hw:0,3 so q6cvp recreates its session on the new MI2S port
and ASoC powers up the target backend DAI (pm8916-wcd EAR_S or AW88194A).

Usage:
  cat-s22flip-voice-audio [earpiece|speaker]
Signals:
  SIGUSR1 -> live-switch to earpiece (re-opens CS-Voice on PRI_MI2S_RX)
  SIGUSR2 -> live-switch to speaker (re-opens CS-Voice on QUIN_MI2S_RX + AW88194A)
  SIGTERM/SIGINT -> stop CS-Voice cleanly and restore HiFi media mixers
"""
import ctypes
import signal
import subprocess
import sys
import time

RUNNING = True
WANT_SPEAKER = False
ROUTE_DIRTY = False


def amixer(name: str, val: str) -> None:
    subprocess.run(
        ["amixer", "-c", "0", "-q", "cset", f"name={name}", val],
        stdout=subprocess.DEVNULL,
        stderr=subprocess.DEVNULL,
    )


def apply_route(speaker: bool) -> None:
    # Disconnect competing media frontends while voice call owns MI2S backends
    amixer("QUIN_MI2S_RX Audio Mixer MultiMedia1", "0")
    amixer("PRI_MI2S_RX Audio Mixer MultiMedia3", "0")
    amixer("MultiMedia2 Mixer TERT_MI2S_TX", "0")

    amixer("DEC1 MUX", "ADC1")
    amixer("ADC1 Volume", "8")
    amixer("CS-Voice Capture Mixer TERT_MI2S_TX", "1")
    if speaker:
        amixer("PRI_MI2S_RX Voice Mixer CS-Voice", "0")
        amixer("EAR_S", "ZERO")
        amixer("RDAC2 MUX", "ZERO")
        amixer("RX1 MIX1 INP1", "ZERO")
        amixer("QUIN_MI2S_RX Voice Mixer CS-Voice", "1")
        amixer("Speaker Playback Volume", "96")
    else:
        amixer("QUIN_MI2S_RX Voice Mixer CS-Voice", "0")
        amixer("RX1 MIX1 INP1", "RX1")
        amixer("RDAC2 MUX", "RX1")
        amixer("RX1 Digital Volume", "96")
        amixer("EAR_S", "Switch")
        amixer("PRI_MI2S_RX Voice Mixer CS-Voice", "1")


def teardown_route() -> None:
    amixer("PRI_MI2S_RX Voice Mixer CS-Voice", "0")
    amixer("QUIN_MI2S_RX Voice Mixer CS-Voice", "0")
    amixer("CS-Voice Capture Mixer TERT_MI2S_TX", "0")
    amixer("EAR_S", "ZERO")
    amixer("RDAC2 MUX", "ZERO")
    amixer("RX1 MIX1 INP1", "ZERO")
    # Restore HiFi PipeWire media mixers cleanly after call
    amixer("QUIN_MI2S_RX Audio Mixer MultiMedia1", "1")
    amixer("PRI_MI2S_RX Audio Mixer MultiMedia3", "1")
    amixer("MultiMedia2 Mixer TERT_MI2S_TX", "1")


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


def close_pair(alsa: ctypes.CDLL, p_play: ctypes.c_void_p, p_cap: ctypes.c_void_p) -> None:
    if p_play.value:
        alsa.snd_pcm_close(p_play)
    if p_cap.value:
        alsa.snd_pcm_close(p_cap)


def on_stop(_sig, _frame) -> None:
    global RUNNING
    RUNNING = False


def on_earpiece(_sig, _frame) -> None:
    global WANT_SPEAKER, ROUTE_DIRTY
    if WANT_SPEAKER:
        WANT_SPEAKER = False
        ROUTE_DIRTY = True


def on_speaker(_sig, _frame) -> None:
    global WANT_SPEAKER, ROUTE_DIRTY
    if not WANT_SPEAKER:
        WANT_SPEAKER = True
        ROUTE_DIRTY = True


def main() -> int:
    global WANT_SPEAKER, ROUTE_DIRTY
    WANT_SPEAKER = len(sys.argv) > 1 and sys.argv[1].lower() == "speaker"
    signal.signal(signal.SIGTERM, on_stop)
    signal.signal(signal.SIGINT, on_stop)
    signal.signal(signal.SIGUSR1, on_earpiece)
    signal.signal(signal.SIGUSR2, on_speaker)

    alsa = ctypes.CDLL("libasound.so.2")
    apply_route(WANT_SPEAKER)
    p_play = open_hostless(alsa, 0)
    p_cap = open_hostless(alsa, 1)

    try:
        while RUNNING:
            if ROUTE_DIRTY:
                ROUTE_DIRTY = False
                close_pair(alsa, p_play, p_cap)
                time.sleep(0.08)
                apply_route(WANT_SPEAKER)
                p_play = open_hostless(alsa, 0)
                p_cap = open_hostless(alsa, 1)
            time.sleep(0.15)
    finally:
        close_pair(alsa, p_play, p_cap)
        teardown_route()
    return 0


if __name__ == "__main__":
    sys.exit(main())
