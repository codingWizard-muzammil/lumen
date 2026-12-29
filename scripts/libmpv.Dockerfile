# A small libmpv for the release download: only what playing a local video in
# an X11 window needs. Ubuntu's libmpv pulls in about 200 MB of encoders,
# speech voices and the like. scripts/package.sh builds this.
#
# It keeps every video and audio decoder FFmpeg has, GPU decoding (VA-API and
# NVDEC), and sound through PipeWire, PulseAudio or ALSA.
FROM ubuntu:24.04 AS base
RUN apt-get update && DEBIAN_FRONTEND=noninteractive apt-get install -y --no-install-recommends \
    build-essential meson nasm pkg-config python3-jinja2 zlib1g-dev \
    libass-dev libdav1d-dev libffmpeg-nvenc-dev \
    libva-dev libdrm-dev libegl-dev libgl-dev \
    libx11-dev libxext-dev libxpresent-dev libxrandr-dev libxss-dev \
    libasound2-dev libpipewire-0.3-dev libpulse-dev
ENV PKG_CONFIG_PATH=/opt/mpv/lib/pkgconfig

# FFmpeg 6.1.7
FROM base AS ffmpeg
ADD https://github.com/FFmpeg/FFmpeg.git#64f08760e20e4b48b5278f1cc1f8829f3c198f5c /src
WORKDIR /src
# The mjpeg encoder saves still frames and thumbnails.
RUN ./configure --prefix=/opt/mpv --enable-shared --disable-static \
        --disable-autodetect --disable-programs --disable-doc --disable-debug \
        --disable-network --disable-avdevice --disable-muxers \
        --disable-encoders --enable-encoder=mjpeg \
        --disable-protocols --enable-protocol=file \
        --disable-filters --enable-filter=scale,crop,rotate,format,yadif \
        --enable-zlib --enable-libdav1d --enable-libdrm --enable-vaapi \
        --enable-ffnvcodec --enable-nvdec --enable-cuvid \
    && make -j"$(nproc)" && make install

# libplacebo 6.338.2, which mpv needs, with OpenGL only
FROM base AS libplacebo
ADD https://github.com/haasn/libplacebo.git#64c1954570f1cd57f8570a57e51fb0249b57bb90 /src
WORKDIR /src
RUN meson setup build --prefix=/opt/mpv --libdir=lib --buildtype=release \
        --auto-features=disabled -Dopengl=enabled -Ddemos=false \
    && meson install -C build

# mpv 0.37.0, the version Ubuntu 24.04 has
FROM base AS mpv
COPY --from=ffmpeg /opt/mpv /opt/mpv
COPY --from=libplacebo /opt/mpv /opt/mpv
ADD https://github.com/mpv-player/mpv.git#818ce7c51a6b9179307950e919983e0909942098 /src
WORKDIR /src
RUN meson setup build --prefix=/opt/mpv --libdir=lib --buildtype=release \
        --auto-features=disabled -Dlibmpv=true -Dcplayer=false \
        -Dx11=enabled -Degl=enabled -Degl-x11=enabled -Dplain-gl=enabled \
        -Dvector=enabled -Dzlib=enabled -Diconv=enabled \
        -Ddrm=enabled -Dvaapi=enabled -Dvaapi-x11=enabled -Dvaapi-drm=enabled \
        -Dcuda-hwaccel=enabled -Dcuda-interop=enabled \
        -Dalsa=enabled -Dpipewire=enabled -Dpulse=enabled \
    && meson install -C build --strip \
    && strip --strip-unneeded /opt/mpv/lib/*.so

FROM scratch
COPY --from=mpv /opt/mpv/lib/*.so.* /
