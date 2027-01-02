#!/usr/bin/env bash
# Free programs of Ubuntu for two real windows on a computer without a screen: made-up screens, a mouse and keyboard for them, pictures, and
# drawing without a graphics card. Does nothing where they are there.
set -euo pipefail
there() { command -v Xvfb > /dev/null && command -v xdotool > /dev/null && command -v import > /dev/null && ls /usr/share/vulkan/icd.d/lvp* > /dev/null 2>&1 && python3 -c 'import PIL, numpy' 2> /dev/null; }
there && exit
as=; [ "$(id -u)" = 0 ] || as=sudo
get() { $as timeout -k 5 150 apt-get -o Acquire::http::Timeout=10 -o DPkg::Lock::Timeout=60 install -qy --no-install-recommends xvfb xdotool imagemagick libvulkan1 mesa-vulkan-drivers libgl1-mesa-dri libglx-mesa0 python3-pil python3-numpy; }
for _ in 1 2 3; do $as timeout -k 5 60 apt-get update -q && get && break; done
there || { echo "The programs for the windows aren't all there" >&2; exit 1; }
