FROM rust:1-trixie
RUN apt-get update -q && apt-get install -yq --no-install-recommends libwebkit2gtk-4.1-dev librsvg2-dev libxdo-dev libssl-dev xvfb xauth dbus-x11 strace procps python3 nodejs git imagemagick x11-apps >/dev/null
# For gpui: its libraries, and Mesa's software Vulkan driver, because the container has no GPU.
RUN apt-get install -yq --no-install-recommends clang libfontconfig-dev libwayland-dev libxkbcommon-x11-dev libx11-xcb-dev libvulkan1 mesa-vulkan-drivers vulkan-tools fonts-dejavu-core weston >/dev/null
