# SPDX-License-Identifier: Apache-2.0

include device/waydroid/waydroid/BoardConfig.mk

# Plain ARMv8.0. Lepton's own target uses ARMv8.2 instructions, which the
# PinePhone Pro's processor does not have.
TARGET_ARCH := arm64
TARGET_ARCH_VARIANT := armv8-a
TARGET_CPU_ABI := arm64-v8a
TARGET_CPU_VARIANT := generic

AUDIOSERVER_MULTILIB := first

BOARD_MESA3D_GALLIUM_DRIVERS := panfrost
BOARD_MESA3D_VULKAN_DRIVERS := panfrost
# Panfrost's helper shaders are compiled with prebuilts/mesa-tools.
BOARD_MESA3D_MESON_ARGS += -Dmesa-clc=system -Dprecomp-compiler=system
