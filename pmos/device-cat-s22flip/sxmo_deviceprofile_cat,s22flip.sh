#!/bin/sh
# Cat S22 Flip (QM215)
# SPDX-License-Identifier: AGPL-3.0-only
# Copyright 2026 crisazas

export SXMO_MONITOR="DSI-1"
export SXMO_TOUCHSCREEN_ID="0:0:Chipsemi_CHSC5x_Touchscreen"
export SXMO_POWER_BUTTON="0:0:pm8941_pwrkey"
export SXMO_VOLUME_BUTTON="1:1:gpio-keys 0:0:pm8941_resin"
export SXMO_SWAY_SCALE="1"
export SXMO_MIN_BRIGHTNESS="1"
