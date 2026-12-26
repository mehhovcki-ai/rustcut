#!/bin/bash
# Build the small ffmpeg that ships with rustcut for Windows. Runs on the build machine:
#   tools/remote.sh tools/ffmpeg.sh
# It opens every format ffmpeg can open by itself, and has only the encoders, filters and file
# formats rustcut writes. ffmpeg.exe and ffprobe.exe share their code through the av*.dll files.
# A new filter, encoder or output format in the Rust code has to be added at the end of this file.
# Result: ~/rustcut/ffmpeg-small/bin
set -e
here=$(cd "$(dirname "$0")" && pwd)
work=~/rustcut/ff
out=$work/libs
host=x86_64-w64-mingw32
jobs=12
mkdir -p "$work" "$out"
cd "$work"

# A failed job may already be gone from jobs -p by the time the last one starts.
pids=()
start() { "$@" & pids+=("$!"); }
wait_all() {
    local pid failed=0
    for pid in "${pids[@]}"; do wait "$pid" || failed=1; done
    pids=()
    return "$failed"
}

get() { # folder, address, tag
    [ -d "$1" ] || git -c advice.detachedHead=false clone -q --depth 1 -b "$3" --recurse-submodules --shallow-submodules "$2" "$1"
}
start get zlib https://github.com/madler/zlib.git v1.4
start get x264 https://code.videolan.org/videolan/x264.git stable
start get x265 https://bitbucket.org/multicoreware/x265_git.git 4.2
start get svt https://gitlab.com/AOMediaCodec/SVT-AV1.git v4.3.0
start get dav1d https://code.videolan.org/videolan/dav1d.git 1.5.5
start get vpx https://github.com/webmproject/libvpx.git v1.17.0
start get zimg https://github.com/sekrit-twc/zimg.git release-3.0.6
start get vpl https://github.com/intel/libvpl.git v2.18.0
start get amf https://github.com/GPUOpen-LibrariesAndSDKs/AMF.git v1.5.2
# newer headers would ask for newer NVIDIA drivers, these work from driver 522 (2022) on
start get nv https://github.com/FFmpeg/nv-codec-headers.git n12.0.16.1
start get ffmpeg https://github.com/FFmpeg/FFmpeg.git n9.1
get_lame() {
    [ -d lame ] && return
    curl -sSfL https://downloads.sourceforge.net/project/lame/lame/3.100/lame-3.100.tar.gz -o lame.tgz &&
        echo "ddfe36cab873794038ae2c1210557ad34857a4b6bdc515785d1da9e175b1da1e  lame.tgz" | sha256sum -c --quiet &&
        mkdir lame && tar xzf lame.tgz -C lame --strip-components 1
}
start get_lame
wait_all

export PKG_CONFIG_LIBDIR=$out/lib/pkgconfig PKG_CONFIG_PATH=
export CC=$host-clang CXX=$host-clang++ AR=llvm-ar RANLIB=llvm-ranlib STRIP=llvm-strip NM=llvm-nm
# unused functions are left out of the finished files
export CFLAGS="-O2 -ffunction-sections -fdata-sections" CXXFLAGS="-O2 -ffunction-sections -fdata-sections"
cat > mingw.cmake <<C
set(CMAKE_SYSTEM_NAME Windows)
set(CMAKE_SYSTEM_PROCESSOR x86_64)
set(CMAKE_C_COMPILER $host-clang)
set(CMAKE_CXX_COMPILER $host-clang++)
set(CMAKE_RC_COMPILER $host-windres)
set(CMAKE_AR $(command -v llvm-ar))
set(CMAKE_RANLIB $(command -v llvm-ranlib))
set(CMAKE_ASM_NASM_COMPILER nasm)
set(CMAKE_FIND_ROOT_PATH $out)
set(CMAKE_FIND_ROOT_PATH_MODE_PROGRAM NEVER)
C
cat > mingw.meson <<C
[binaries]
c = '$host-clang'
cpp = '$host-clang++'
ar = 'llvm-ar'
strip = 'llvm-strip'
windres = '$host-windres'
[host_machine]
system = 'windows'
cpu_family = 'x86_64'
cpu = 'x86_64'
endian = 'little'
C
cm() { # folder with CMakeLists, build folder, options
    local src=$1 dir=$2; shift 2
    cmake -G Ninja -S "$src" -B "$dir" -DCMAKE_TOOLCHAIN_FILE="$work/mingw.cmake" -DCMAKE_BUILD_TYPE=Release -DCMAKE_INSTALL_PREFIX="$out" \
        -DCMAKE_INSTALL_LIBDIR=lib -DBUILD_SHARED_LIBS=OFF -DCMAKE_POLICY_VERSION_MINIMUM=3.5 "$@" && ninja -C "$dir" -j$jobs install
}
step() { # name, function: run once in a shell of its own, keep the log
    [ -f "$1.done" ] && return
    if ("$2") > "$1.log" 2>&1; then touch "$1.done"; echo "built $1"; else echo "FAILED $1"; tail -15 "$1.log"; return 1; fi
}
b_zlib() { cd zlib && make -f win32/Makefile.gcc PREFIX=$host- CC=$CC AR=llvm-ar STRIP=llvm-strip RC=$host-windres libz.a &&
    mkdir -p "$out/include" "$out/lib/pkgconfig" && cp zlib.h zconf.h "$out/include/" && cp libz.a "$out/lib/"; }
b_x264() { cd x264 && AS=nasm ./configure --host=$host --prefix="$out" --enable-static --disable-cli --disable-opencl --bit-depth=8 --chroma-format=420 --disable-interlaced && make -j$jobs install; }
b_x265() { cm x265/source x265/b -DENABLE_SHARED=OFF -DENABLE_CLI=OFF -DHIGH_BIT_DEPTH=OFF -DENABLE_PIC=ON && sed -i 's/ -lgcc_s\b//g; s/ -lgcc\b//g; s/-lstdc++/-lc++/g' "$out/lib/pkgconfig/x265.pc"; }
b_svt() { cm svt svt/b -DBUILD_APPS=OFF -DBUILD_TESTING=OFF -DSVT_AV1_LTO=OFF; }
b_dav1d() { cd dav1d && meson setup b --cross-file ../mingw.meson --prefix="$out" --libdir=lib --default-library=static --buildtype=release -Denable_tools=false -Denable_tests=false && ninja -C b -j$jobs install; }
b_vpx() { cd vpx && CROSS=$host- AS=nasm LD=$CXX ./configure --target=x86_64-win64-gcc --prefix="$out" --disable-examples --disable-tools --disable-docs --disable-unit-tests \
    --disable-vp8-encoder --disable-vp9-encoder --disable-webm-io --enable-static --disable-shared && make -j$jobs install; }
b_zimg() { cd zimg && ./autogen.sh && CXXFLAGS="$CXXFLAGS -include exception" ./configure --host=$host --prefix="$out" --enable-static --disable-shared && make -j$jobs install && sed -i 's/-lstdc++/-lc++/g' "$out/lib/pkgconfig/zimg.pc"; }
b_lame() { cd lame && ./configure --host=$host --prefix="$out" --enable-static --disable-shared --disable-frontend --disable-decoder && make -j$jobs install; }
b_vpl() { cm vpl vpl/b -DBUILD_TESTS=OFF -DBUILD_EXAMPLES=OFF -DBUILD_TOOLS=OFF -DINSTALL_EXAMPLE_CODE=OFF -DUSE_MSVC_STATIC_RUNTIME=OFF && sed -i 's/-lstdc++/-lc++/g' "$out/lib/pkgconfig/vpl.pc"; }
b_headers() { make -C nv PREFIX="$out" install && mkdir -p "$out/include/AMF" && cp -r amf/amf/public/include/* "$out/include/AMF/"; }
step headers b_headers
for l in zlib x264 x265 svt dav1d vpx zimg lame vpl; do start step "$l" "b_$l"; done
wait_all

all() { local flag=$1; shift; for x in "$@"; do printf -- '--enable-%s=%s ' "$flag" "$x"; done; }
b_ffmpeg() {
    rm -rf ffmpeg-b && mkdir ffmpeg-b && cd ffmpeg-b
    ../ffmpeg/configure --prefix="$HOME/rustcut/ffmpeg-small" --target-os=mingw32 --arch=x86_64 --enable-cross-compile --cross-prefix=$host- \
        --cc=$CC --cxx=$CXX --ar=llvm-ar --ranlib=llvm-ranlib --nm=llvm-nm --strip=llvm-strip --windres=$host-windres --pkg-config=pkg-config --pkg-config-flags=--static \
        --extra-cflags="-I$out/include -ffunction-sections -fdata-sections" --extra-ldflags="-L$out/lib -static -Wl,--gc-sections" --extra-libs="-lc++ -lunwind" \
        --enable-shared --disable-static --enable-gpl --enable-version3 --disable-debug --disable-doc --disable-network --disable-iconv --disable-autodetect \
        --disable-ffplay --disable-programs --enable-ffmpeg --enable-ffprobe \
        --enable-zlib --enable-libx264 --enable-libx265 --enable-libsvtav1 --enable-libdav1d --enable-libvpx --enable-libzimg --enable-libmp3lame \
        --enable-ffnvcodec --enable-nvenc --enable-nvdec --enable-cuvid --enable-amf --enable-libvpl --enable-d3d11va --enable-dxva2 --enable-d3d12va \
        --disable-encoders --disable-muxers --disable-filters --disable-protocols --disable-indevs --disable-outdevs \
        $(all protocol file pipe) $(all indev lavfi) \
        $(all encoder h264_nvenc hevc_nvenc av1_nvenc h264_amf hevc_amf av1_amf h264_qsv hevc_qsv av1_qsv h264_mf hevc_mf libx264 libx265 libsvtav1 \
            aac libmp3lame pcm_s16le pcm_s24le pcm_f32le flac gif png mjpeg rawvideo prores_ks dnxhd wrapped_avframe ass srt mov_text) \
        $(all muxer mp4 mov matroska webm gif mp3 wav flac rawvideo pcm_s16le pcm_f32le image2 image2pipe mjpeg null srt webvtt adts) \
        $(all filter aresample aformat atempo asetpts atrim anull anullsink anullsrc abuffer abuffersink aevalsrc sine volume loudnorm ebur128 highpass lowpass \
            afftdn arnndn silencedetect amix apad areverse channelmap pan asplit \
            buffer buffersink color format fps null nullsink nullsrc scale setpts settb setparams setsar setdar split select trim transpose rotate hflip vflip crop pad \
            zscale tonemap palettegen paletteuse geq testsrc testsrc2 mandelbrot gradients overlay alphaextract alphamerge lut3d minterpolate \
            blackdetect freezedetect scdet yadif bwdif deshake thumbnail tile hwdownload hwupload scale_d3d11 premultiply unpremultiply signalstats xstack colormatrix) \
        && make -j$jobs && make install
}
rm -f ffmpeg.done
step ffmpeg b_ffmpeg
cd ~/rustcut/ffmpeg-small/bin
llvm-strip *.exe *.dll
cp "$work/ffmpeg/COPYING.GPLv3" ../LICENSE.txt
ls -la
