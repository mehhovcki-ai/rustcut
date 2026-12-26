#!/bin/bash
# Build the small ffmpeg that ships with rustcut. On the build machine: tools/remote.sh tools/ffmpeg.sh for Windows,
# tools/remote.sh tools/ffmpeg.sh linux for Linux. The one for the Mac is made on a Mac, .github/workflows/mac.yml does it.
# It opens every format ffmpeg can open by itself, and has only the encoders, filters and file
# formats rustcut writes. ffmpeg and ffprobe share their code through the av*.dll, libav*.so or libav*.dylib files.
# A new filter, encoder or output format in the Rust code has to be added at the end of this file. What only one
# of the systems has stands there too, configure leaves it out on the other.
# Result: ~/rustcut/ffmpeg-small/bin, for Linux ~/rustcut/ffmpeg-small-linux/bin
set -e
here=$(cd "$(dirname "$0")" && pwd)
linux=; [ "$1" != linux ] || linux=-linux
work=~/rustcut/ff$linux
out=$work/libs small=~/rustcut/ffmpeg-small$linux
mac=; [ "$(uname)" != Darwin ] || mac=1
jobs=12; [ -z "$mac" ] || jobs=$(sysctl -n hw.ncpu)
mkdir -p "$work" "$out"
cd "$work"

get() { # folder, address, tag, and the commit it has to be: a tag or a branch can be moved
    [ -d "$1" ] || git -c advice.detachedHead=false clone -q --depth 1 -b "$3" --recurse-submodules --shallow-submodules "$2" "$1"
    [ "$(git -C "$1" rev-parse HEAD)" = "$4" ] || { git -C "$1" fetch -q --depth 1 origin "$4" && git -C "$1" checkout -q "$4" && git -C "$1" submodule -q update --init --recursive --depth 1 || kill $$; }
}
[ "$mac" ] || get zlib https://github.com/madler/zlib.git v1.4 99623ef7097352da7993ba614161fd6a311e046e &
get x264 https://code.videolan.org/videolan/x264.git stable b35605ace3ddf7c1a5d67a2eb553f034aef41d55 &
get x265 https://bitbucket.org/multicoreware/x265_git.git 4.2 e444744c03978c1fb4e037168967020cf2648427 &
get svt https://gitlab.com/AOMediaCodec/SVT-AV1.git v4.3.0 e3d63405f9ba8219913a7276c2c47d10e5d022fe &
get dav1d https://code.videolan.org/videolan/dav1d.git 1.5.5 6c7bee685677fd997a431302be4fea8ea4017606 &
get vpx https://github.com/webmproject/libvpx.git v1.17.0 6df3ec34557879fff673706f4a1d9fbd0f3a6f0e &
get zimg https://github.com/sekrit-twc/zimg.git release-3.0.6 f819b14e8f39d1282400b0d9543e8ef73c1b2bbd &
[ "$mac" ] || get vpl https://github.com/intel/libvpl.git v2.18.0 614c133fb0996eb3058af8ad297cbe7c8db01b31 &
[ "$mac" ] || get amf https://github.com/GPUOpen-LibrariesAndSDKs/AMF.git v1.5.2 eadd00804d5f7e5cd8c85d540073198312870776 &
# newer headers would ask for newer NVIDIA drivers, these work from driver 522 (2022) on
[ "$mac" ] || get nv https://github.com/FFmpeg/nv-codec-headers.git n12.0.16.1 451da99614412a7f9526ef301a5ee0c7a6f9ad76 &
get ffmpeg https://github.com/FFmpeg/FFmpeg.git n9.1 74e4393595cf2b5857f0da925c4e0dd74ea306e5 &
[ -d lame ] || { curl -sSfL https://downloads.sourceforge.net/project/lame/lame/3.100/lame-3.100.tar.gz -o lame.tgz &&
    echo "ddfe36cab873794038ae2c1210557ad34857a4b6bdc515785d1da9e175b1da1e  lame.tgz" | shasum -a 256 -c --quiet && mkdir lame && tar xzf lame.tgz -C lame --strip-components 1; } &
# what only Linux needs: how one talks to VA-API and Vulkan, and the parts of X11 that show the screen
if [ "$linux" ]; then
    # Version 2.14 (2022) is the oldest that knows everything ffmpeg wants to do with it
    get va https://github.com/intel/libva.git 2.14.0 eec9f7132d4677575f929fc1dd3babc349cc56da &
    # newer headers lost a name that ffmpeg 9.1 still uses
    get vulkan https://github.com/KhronosGroup/Vulkan-Headers.git vulkan-sdk-1.4.341.0 b5c8f996196ba4aa6d8f97e52b5d3b6e70f7e4e2 &
    while read -r sum dir file; do
        [ -d "$dir" ] || { curl -sSfL "https://xorg.freedesktop.org/archive/individual/$file.tar.xz" -o $dir.txz &&
            echo "$sum  $dir.txz" | sha256sum -c --quiet && mkdir $dir && tar xf $dir.txz -C $dir --strip-components 1; } &
    done <<'X'
2c1bacd2110f4799f74de6ebb714b94cf6f80fb112316b1219480fd22562148c xcbproto proto/xcb-proto-1.17.0
372225fd40815b8423547f5d890c5debc72e88b91088fbfb13158c20495ccb59 xproto proto/xorgproto-2024.1
74d0e4dfa3d39ad8939e99bda37f5967aba528211076828464d2777d477fc0fb xau lib/libXau-1.0.12
599ebf9996710fea71622e6e184f3a8ad5b43d0e5fa8c4e407123c88a59a6d55 xcb lib/libxcb-1.17.0
X
fi
wait

export PKG_CONFIG_LIBDIR=$out/lib/pkgconfig PKG_CONFIG_PATH=
if [ "$mac" ]; then
    export CC=clang CXX=clang++ MACOSX_DEPLOYMENT_TARGET=11.0 LIBTOOLIZE=glibtoolize
    for_host=() toolchain=() cross=() vpx=(--target="$(uname -m)-darwin20-gcc") x264=() vpx_env=()
    [ "$(uname -m)" = arm64 ] || export AS=nasm # Apple's own chips take the compiler for this
elif [ "$linux" ]; then
    . "$here/zig.sh"
    PKG_CONFIG_LIBDIR+=:$out/share/pkgconfig # what describes X11 is only data and lies there
    export CC=$zig/cc CXX=$zig/c++ AR=llvm-ar RANLIB=llvm-ranlib STRIP=llvm-strip NM=llvm-nm
    for_host=() toolchain=() cross=() vpx=(--target=x86_64-linux-gcc) x264=(AS=nasm) vpx_env=(AS=nasm LD=$CXX)
else
    host=x86_64-w64-mingw32
    export CC=$host-clang CXX=$host-clang++ AR=llvm-ar RANLIB=llvm-ranlib STRIP=llvm-strip NM=llvm-nm
    for_host=(--host=$host) toolchain=(-DCMAKE_TOOLCHAIN_FILE="$work/mingw.cmake") cross=(--cross-file ../mingw.meson) vpx=(--target=x86_64-win64-gcc)
    x264=(AS=nasm) vpx_env=(CROSS=$host- AS=nasm LD=$CXX)
fi
# unused functions are left out of the finished files, and the folders of this machine out of the names in them
export CFLAGS="-O2 -ffunction-sections -fdata-sections -ffile-prefix-map=$HOME=" CXXFLAGS="-O2 -ffunction-sections -fdata-sections -ffile-prefix-map=$HOME="
nameless() { sed -i.bak "s#$HOME##g" "$@"; } # they also remember how they were configured
[ "$mac$linux" ] || cat > mingw.cmake <<C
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
[ "$mac$linux" ] || cat > mingw.meson <<C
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
    cmake -G Ninja -S "$src" -B "$dir" "${toolchain[@]}" -DCMAKE_BUILD_TYPE=Release -DCMAKE_INSTALL_PREFIX="$out" \
        -DCMAKE_INSTALL_LIBDIR=lib -DBUILD_SHARED_LIBS=OFF -DCMAKE_POLICY_VERSION_MINIMUM=3.5 "$@" && ninja -C "$dir" -j$jobs install
}
step() { # name, function: run once in a shell of its own, keep the log
    [ -f "$1.done" ] && return
    if ("$2") > "$1.log" 2>&1; then touch "$1.done"; echo "built $1"; else echo "FAILED $1"; tail -15 "$1.log"; return 1; fi
}
b_zlib() { cd zlib && make -f win32/Makefile.gcc PREFIX=$host- CC=$CC AR=llvm-ar STRIP=llvm-strip RC=$host-windres libz.a &&
    mkdir -p "$out/include" "$out/lib/pkgconfig" && cp zlib.h zconf.h "$out/include/" && cp libz.a "$out/lib/"; }
[ -z "$linux" ] || b_zlib() { cd zlib && ./configure --static --prefix="$out" && make -j$jobs libz.a && make install; }
b_x264() { cd x264 && env "${x264[@]}" ./configure "${for_host[@]}" --prefix="$out" --enable-static --disable-cli --disable-opencl --bit-depth=8 --chroma-format=420 --disable-interlaced && make -j$jobs install; }
# x265 4.2 reads past the end of a list when Linux tells it of more than 64 processors (Windows counts them in groups of 64). It
# starts as many threads as it finds there: none, hundreds, or until all memory is gone. This is the line of its next version
fix_x265() {
    local at=x265/source/common/threadpool.cpp new='X265_MIN(MAX_POOL_THREADS, threadsPerPool[node])'
    sed -i "s/int numThreads = threadsPerPool\[node\];/int numThreads = (p->bThreadedME) ? threadsPerPool[node] : $new;/" $at && grep -qF "$new" $at
}
b_x265() { { [ -z "$linux" ] || fix_x265; } && cm x265/source x265/b -DENABLE_SHARED=OFF -DENABLE_CLI=OFF -DHIGH_BIT_DEPTH=OFF -DENABLE_PIC=ON && { [ "$mac" ] || sed -i 's/ -lgcc_s\b//g; s/ -lgcc\b//g; s/-lstdc++/-lc++/g' "$out/lib/pkgconfig/x265.pc"; }; }
b_svt() { cm svt svt/b -DBUILD_APPS=OFF -DBUILD_TESTING=OFF -DSVT_AV1_LTO=OFF; }
b_dav1d() { cd dav1d && meson setup b "${cross[@]}" --prefix="$out" --libdir=lib --default-library=static --buildtype=release -Denable_tools=false -Denable_tests=false && ninja -C b -j$jobs install; }
b_vpx() { cd vpx && env "${vpx_env[@]}" ./configure "${vpx[@]}" --prefix="$out" --disable-examples --disable-tools --disable-docs --disable-unit-tests \
    --disable-vp8-encoder --disable-vp9-encoder --disable-webm-io --enable-static --disable-shared && nameless vpx_config.c && make -j$jobs install; }
b_zimg() { cd zimg && ./autogen.sh && CXXFLAGS="$CXXFLAGS -include exception" ./configure "${for_host[@]}" --prefix="$out" --enable-static --disable-shared && make -j$jobs install && { [ "$mac" ] || sed -i 's/-lstdc++/-lc++/g' "$out/lib/pkgconfig/zimg.pc"; }; }
b_lame() { cd lame && ./configure "${for_host[@]}" --prefix="$out" --enable-static --disable-shared --disable-frontend --disable-decoder && make -j$jobs install; }
b_vpl() { cm vpl vpl/b -DBUILD_TESTS=OFF -DBUILD_EXAMPLES=OFF -DBUILD_TOOLS=OFF -DINSTALL_EXAMPLE_CODE=OFF -DUSE_MSVC_STATIC_RUNTIME=OFF -DMFX_MODULES_DIR=/usr/lib && sed -i 's/-lstdc++/-lc++/g' "$out/lib/pkgconfig/vpl.pc"; }
# ffmpeg wants libva linked, and then it would not start on a computer without it. This stands in for it: it opens the libva
# of the system when there is one and hands every call on. Where there is none the first call finds no display, which is what
# ffmpeg expects of a computer without such a card.
b_va() {
    mkdir -p "$out"/{include/va,lib/pkgconfig} && cp va/va/*.h "$out/include/va/" &&
        sed 's/@VA_API_MAJOR_VERSION@/1/; s/@VA_API_MINOR_VERSION@/14/; s/@VA_API_MICRO_VERSION@/0/; s/@VA_API_VERSION@/1.14.0/' va/va/va_version.h.in > "$out/include/va/va_version.h" &&
        {
            cat <<'C'
#include <dlfcn.h>
static long no_display(void) { return 0; }
static long unknown(void) { return 0x14; } /* VA_STATUS_ERROR_UNIMPLEMENTED, an older libva does not have all of them */
#define ONE(n) static void *p_##n __attribute__((used)) = no_display; \
    __asm__(".text\n.globl " #n "\n.hidden " #n "\n.type " #n ", @function\n" #n ":\n jmp *p_" #n "(%rip)\n");
C
            names=$(grep -ohE '\bva[A-Z][A-Za-z0-9]+ *\(' va/va/va.h va/va/va_vpp.h va/va/va_str.h va/va/drm/va_drm.h | tr -d ' (' | sort -u)
            printf 'ONE(%s)\n' $names
            echo '__attribute__((constructor)) static void load(void) {'
            echo '    void *va = dlopen("libva-drm.so.2", RTLD_NOW), *f; /* finds the names of libva.so.2 too, which it needs itself */'
            echo '    if (!va) return;'
            printf '    f = dlsym(va, "%s"); p_%s = f ? f : unknown;\n' $(for n in $names; do echo $n $n; done)
            echo '}'
        } > va.c && cp va/va/drm/va_drm.h "$out/include/va/" && $CC -O2 -fPIC -c va.c -o va.o && rm -f "$out/lib/libva.a" && $AR rcs "$out/lib/libva.a" va.o &&
        for p in libva libva-drm; do
            printf 'Name: %s\nDescription: opened when it is there\nVersion: 1.14.0\nCflags: -I%s\nLibs: -L%s -lva -ldl\n' $p "$out/include" "$out/lib" > "$out/lib/pkgconfig/$p.pc"
        done
}
b_vulkan() { cp -r vulkan/include/* "$out/include/"; }
b_xcb() {
    for d in xcbproto xproto xau xcb; do
        (cd $d && ./configure --prefix="$out" --enable-static --disable-shared --with-pic --disable-devel-docs && make -j$jobs install) || return
    done
}
b_headers() { make -C nv PREFIX="$out" install && mkdir -p "$out/include/AMF" && cp -r amf/amf/public/include/* "$out/include/AMF/"; }
libs="x264 x265 svt dav1d vpx zimg lame"
[ "$mac" ] || { libs="zlib vpl $libs"; step headers b_headers; }
[ -z "$linux" ] || libs="$libs va vulkan xcb"
fail=0
for l in $libs; do (step $l b_$l) & done
for job in $(jobs -p); do wait $job || fail=1; done
[ $fail = 0 ] || exit 1

all() { local flag=$1; shift; for x in "$@"; do printf -- '--enable-%s=%s ' "$flag" "$x"; done; }
b_ffmpeg() {
    # why is written in the patch
    git -C ffmpeg checkout -q . && patch -d ffmpeg -p1 < "$here/gfxcapture.patch" || return 1
    rm -rf ffmpeg-b && mkdir ffmpeg-b && cd ffmpeg-b
    # what a graphics card needs, and how the libraries find each other
    if [ "$mac" ]; then
        system=(--install-name-dir=@loader_path --enable-videotoolbox)
        flags=-Wl,-dead_strip libs=-lc++
    elif [ "$linux" ]; then
        system=(--ar=llvm-ar --ranlib=llvm-ranlib --nm=llvm-nm --strip=llvm-strip
            --enable-ffnvcodec --enable-nvenc --enable-nvdec --enable-cuvid --enable-amf --enable-libvpl --enable-vaapi --enable-vulkan
            --enable-libxcb --enable-libxcb-shm --enable-libxcb-shape --enable-libxcb-xfixes)
        devices="xcbgrab v4l2" # what shows the screen, and cameras
        # They look for the libraries beside them, wherever that is. In a file, or make and the shell eat the dollar
        echo '-Wl,-rpath,$ORIGIN' > ../rpath
        flags="-Wl,--gc-sections @$work/rpath" libs="-lc++ -ldl -lm"
    else
        system=(--target-os=mingw32 --arch=x86_64 --enable-cross-compile --cross-prefix=$host-
            --ar=llvm-ar --ranlib=llvm-ranlib --nm=llvm-nm --strip=llvm-strip --windres=$host-windres
            --enable-ffnvcodec --enable-nvenc --enable-nvdec --enable-cuvid --enable-amf --enable-libvpl --enable-d3d11va --enable-dxva2 --enable-d3d12va)
        devices="gdigrab dshow"
        flags="-static -Wl,--gc-sections" libs="-lc++ -lunwind"
    fi
    # HAVE_SYSCTL below: glibc 2.28 still had that, but nobody has its header any more
    ../ffmpeg/configure --prefix="$small" "${system[@]}" --cc=$CC --cxx=$CXX --pkg-config=pkg-config --pkg-config-flags=--static \
        --extra-cflags="-I$out/include -ffunction-sections -fdata-sections" --extra-ldflags="-L$out/lib $flags" --extra-libs="$libs" \
        --enable-shared --disable-static --enable-gpl --enable-version3 --disable-debug --disable-doc --disable-network --disable-iconv --disable-autodetect \
        --disable-ffplay --disable-programs --enable-ffmpeg --enable-ffprobe \
        --enable-zlib --enable-libx264 --enable-libx265 --enable-libsvtav1 --enable-libdav1d --enable-libvpx --enable-libzimg --enable-libmp3lame \
        --disable-encoders --disable-muxers --disable-filters --disable-protocols --disable-indevs --disable-outdevs \
        $(all protocol file pipe) $(all indev lavfi $devices) \
        $(all encoder h264_nvenc hevc_nvenc av1_nvenc h264_amf hevc_amf av1_amf h264_qsv hevc_qsv av1_qsv h264_vaapi hevc_vaapi av1_vaapi h264_mf hevc_mf h264_videotoolbox hevc_videotoolbox libx264 libx265 libsvtav1 \
            aac libmp3lame pcm_s16le pcm_s24le pcm_f32le flac gif png mjpeg rawvideo prores_ks dnxhd wrapped_avframe ass srt movtext) \
        $(all muxer mp4 mov matroska webm gif mp3 wav flac rawvideo pcm_s16le pcm_f32le image2 image2pipe mjpeg null srt webvtt adts) \
        $(all filter aresample aformat atempo asetpts atrim anull anullsink anullsrc aevalsrc sine volume loudnorm ebur128 highpass lowpass \
            afftdn arnndn silencedetect amix apad areverse channelmap pan asplit \
            color format fps null nullsink nullsrc scale setpts settb setparams setsar setdar split select trim transpose rotate hflip vflip crop pad \
            zscale tonemap palettegen paletteuse geq testsrc testsrc2 mandelbrot gradients overlay alphaextract alphamerge lut3d minterpolate \
            blackdetect freezedetect scdet yadif bwdif deshake thumbnail tile hwdownload hwupload scale_d3d11 premultiply unpremultiply signalstats xstack colormatrix gfxcapture) \
        && { ! grep "did not match anything" ffbuild/config.log; } && nameless config.h \
        && { [ -z "$linux" ] || sed -i 's/HAVE_SYSCTL 1/HAVE_SYSCTL 0/' config.h; } \
        && make -j$jobs && make install # a wrong name is only a warning to it
}
rm -f ffmpeg.done
step ffmpeg b_ffmpeg
cd "$small/bin"
if [ "$mac" ]; then
    # the name with only the big number is the one the programs ask for
    for f in ../lib/*.*.dylib; do [[ $(basename "$f") == *.*.*.dylib ]] || cp "$f" .; done
    strip -x *.dylib
    codesign --force --sign - *.dylib ffmpeg ffprobe
elif [ "$linux" ]; then
    for f in ../lib/*.so; do cp -L "$f" "$(readelf -d "$f" | sed -n 's/.*(SONAME).*\[\(.*\)\]/\1/p')"; done
    llvm-strip *
    fits_old 'lib(av|sw)[a-z]*\.so\.[0-9]+' *
    # A build can finish and be broken. Never try one without these limits: an x265 took 117 GB here until the machine stood still
    for e in libx264 libx265 libsvtav1; do
        (ulimit -v 8000000 && timeout -k 5 60 ./ffmpeg -v error -f lavfi -i testsrc2=s=1280x720 -frames:v 30 -c:v $e -nostdin -f null -) ||
            { echo "$e does not work, this ffmpeg must not be used"; rm ffmpeg; exit 1; }
    done
else
    llvm-strip *.exe *.dll
fi
# the licence of the whole, then those of the parts, which want to be handed on
cp "$work/ffmpeg/COPYING.GPLv3" ../LICENSE.txt
for f in $(cd "$work" && ls -d {x264,x265,svt,dav1d,vpx,zimg,lame,zlib,vpl,amf,va,xcb,xau}/{LICENSE,COPYING,PATENTS}* 2> /dev/null); do
    printf '\n\n==== %s ====\n\n' "$f" && cat "$work/$f"
done >> ../LICENSE.txt
ls -la
