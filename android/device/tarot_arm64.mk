# SPDX-License-Identifier: Apache-2.0
#
# Lepton's 64-bit image for phones: one image for every ARMv8 phone, with Mesa's
# Panfrost built in. Everything else comes from Lepton's device.

$(call inherit-product, $(SRC_TARGET_DIR)/product/core_64_bit_only.mk)
$(call inherit-product, device/waydroid/waydroid/device.mk)

PRODUCT_NAME := tarot_arm64
PRODUCT_DEVICE := tarot_arm64
PRODUCT_BRAND := Tarot
PRODUCT_MANUFACTURER := Tarot
PRODUCT_MODEL := Tarot phone

# Graphics memory comes from Mesa, through the render node.
PRODUCT_PACKAGES += \
    android.hardware.graphics.allocator@4.0-service.minigbm_gbm_mesa \
    android.hardware.graphics.mapper@4.0-impl.minigbm_gbm_mesa \
    libEGL_mesa \
    libGLESv1_CM_mesa \
    libGLESv2_mesa \
    libgallium_dri \
    libglapi \
    dri_gbm \
    vulkan.panfrost

# Tarot's keyboard edits Android's text fields, and its notification area is an
# inset inside the app.
PRODUCT_PACKAGES += WaydroidHostInput
PRODUCT_SYSTEM_PROPERTIES += \
    persist.waydroid.host_keyboard=true \
    persist.waydroid.host_insets=true

# Tarot has the launcher, so Android's home screen is empty.
PRODUCT_PACKAGES += TarotHome

# Tarot also has the status bar and the gestures.
PRODUCT_SYSTEM_PROPERTIES += qemu.hw.mainkeys=1
DEVICE_PACKAGE_OVERLAYS += device/tarot/overlay
