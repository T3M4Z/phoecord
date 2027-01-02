# shellcheck shell=sh disable=SC2154
# PhoeCord's loader is built for 64-bit ARM only, as Discord Phoenix is.
[ "$ARCH" = "arm64" ] || abort "! PhoeCord needs a 64-bit ARM phone, this one is $ARCH"
[ "$API" -ge 28 ] || abort "! PhoeCord needs Android 9 or later"
ui_print "- PhoeCord loads into Discord only. Restart the phone, then open Discord."
