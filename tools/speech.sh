#!/bin/bash
# Build rustcut-speech, the program that writes down what is said: tools/speech/speech.cpp with whisper.cpp. For Windows and
# Linux on the build machine with tools/remote.sh tools/speech.sh, for the Mac on a Mac, .github/workflows/mac.yml does it.
# The parts for the processor and for the graphics card are libraries beside it that it opens while it runs: the best one for
# the processor, and Vulkan only where a driver is. So nothing has to be installed, and what does not work is left out.
# Result: ~/rustcut/speech-small/{windows,linux,macos}
set -e
here=$(cd "$(dirname "$0")" && pwd)
work=~/rustcut/speech-build out=~/rustcut/speech-small
mac=; [ "$(uname)" != Darwin ] || mac=1
jobs=8; [ -z "$mac" ] || jobs=$(sysctl -n hw.ncpu)
mkdir -p "$work" "$out"
cd "$work"

get() { # folder, address, tag, and the commit it has to be: a tag or a branch can be moved
    [ -d "$1" ] || git -c advice.detachedHead=false clone -q --depth 1 -b "$3" "$2" "$1"
    [ "$(git -C "$1" rev-parse HEAD)" = "$4" ] || { git -C "$1" fetch -q --depth 1 origin "$4" && git -C "$1" checkout -q "$4" || kill $$; }
}
get whisper https://github.com/ggml-org/whisper.cpp.git v1.9.6 96ec4d9823e9d0211944172da35f9f29134af990
if [ -z "$mac" ]; then
    get vulkan https://github.com/KhronosGroup/Vulkan-Headers.git vulkan-sdk-1.4.370.0 ca4ece43971296ea761ab4d80425b2bdc142db71
    get spirv https://github.com/KhronosGroup/SPIRV-Headers.git vulkan-sdk-1.4.370.0 fb1379425b16e58dcbdda7be0f8604a7f5cdce78
    get shaderc https://github.com/google/shaderc.git v2026.5 a990be083b48bd2357fe0c2db553ca92ac125494
    [ -d shaderc/third_party/glslang ] || (cd shaderc && ./utils/git-sync-deps > /dev/null 2>&1)
fi
# Silero, MIT licence. It is so small that it goes into the program
[ -f voice.bin ] || curl -sSfL -o voice.bin https://huggingface.co/ggml-org/whisper-vad/resolve/9ffd54a1e1ee413ddf265af9913beaf518d1639b/ggml-silero-v6.2.0.bin
echo "2aa269b785eeb53a82983a20501ddf7c1d9c48e33ab63a41391ac6c9f7fb6987  voice.bin" | shasum -a 256 -c --quiet
[ -f voice.h ] || python3 -I -c 'import sys; print("static const unsigned char VOICE[] = {" + ",".join(map(str, sys.stdin.buffer.read())) + "};")' < voice.bin > voice.h

step() { # name, function and more: run it in a shell of its own, keep the log
    if ("${@:2}") > "$1.log" 2>&1; then echo "built $1"; else echo "FAILED $1"; tail -25 "$1.log"; exit 1; fi
}
common=(-G Ninja -DCMAKE_BUILD_TYPE=Release -DGGML_NATIVE=OFF -DGGML_OPENMP=OFF -DWHISPER_BUILD_TESTS=OFF -DWHISPER_BUILD_EXAMPLES=OFF)
cpp=(-std=c++17 -O2 -I "$work" -I whisper/include -I whisper/ggml/include "$here/speech/speech.cpp")

if [ "$mac" ]; then
    # every Mac with a chip of Apple has the same, so all of it is one file. Metal comes with macOS
    export MACOSX_DEPLOYMENT_TARGET=11.0
    macos() {
        cmake -S whisper -B b-macos "${common[@]}" -DBUILD_SHARED_LIBS=OFF -DGGML_METAL_EMBED_LIBRARY=ON -DGGML_CPU_ARM_ARCH=armv8.2-a+dotprod+fp16 &&
            ninja -C b-macos -j$jobs whisper parakeet && mkdir -p "$out/macos" &&
            clang++ "${cpp[@]}" -o "$out/macos/rustcut-speech" $(find b-macos -name '*.a') \
                -framework Accelerate -framework Foundation -framework Metal -framework MetalKit &&
            strip "$out/macos/rustcut-speech" && codesign --force --sign - "$out/macos/rustcut-speech"
    }
    step macos macos
    cp whisper/LICENSE "$out/macos/LICENSE.txt"
    ls -la "$out/macos"
    exit
fi

# the compiler for shaders, runs here
glslc() {
    cmake -G Ninja -S shaderc -B b-glslc -DCMAKE_BUILD_TYPE=Release -DCMAKE_C_COMPILER=gcc -DCMAKE_CXX_COMPILER=g++ \
        -DSHADERC_SKIP_TESTS=ON -DSHADERC_SKIP_EXAMPLES=ON -DSHADERC_SKIP_COPYRIGHT_CHECK=ON && ninja -C b-glslc -j$jobs glslc_exe
}
[ -x b-glslc/glslc/glslc ] || step glslc glslc
headers() { cmake -G Ninja -S spirv -B b-spirv -DCMAKE_INSTALL_PREFIX="$work/spirv-here" -DSPIRV_HEADERS_ENABLE_TESTS=OFF && ninja -C b-spirv install; }
[ -d spirv-here ] || step headers headers
# Something to link with that has the names of the functions. The real one belongs to the driver
names=$(grep -ohE 'VKAPI_CALL vk[A-Za-z0-9]+' vulkan/include/vulkan/vulkan_core.h | cut -d' ' -f2 | sort -u)
{ echo "LIBRARY vulkan-1.dll"; echo EXPORTS; echo "$names"; } > vulkan-1.def
llvm-dlltool -m i386:x86-64 -d vulkan-1.def -l libvulkan-1.a
for n in $names; do echo "void $n(void) {}"; done > stub.c
gcc -shared -fPIC -Wl,-soname,libvulkan.so.1 -o libvulkan-stub.so stub.c

host=x86_64-w64-mingw32
cat > mingw.cmake <<C
set(CMAKE_SYSTEM_NAME Windows)
set(CMAKE_SYSTEM_PROCESSOR x86_64)
set(CMAKE_C_COMPILER $host-clang)
set(CMAKE_CXX_COMPILER $host-clang++)
set(CMAKE_RC_COMPILER $host-windres)
C
. "$here/zig.sh"
# Processors from 2008 on. The ones left out get the closest of these
cpus="x64 sse42 sandybridge haswell alderlake skylakex icelake zen4"
build() { # windows or linux
    local to=$out/$1 b=b-$1 more lib
    if [ $1 = windows ]; then
        more=(-DCMAKE_TOOLCHAIN_FILE="$work/mingw.cmake" -DCMAKE_SHARED_LINKER_FLAGS=-static -DCMAKE_MODULE_LINKER_FLAGS=-static) lib=$work/libvulkan-1.a
    else
        b=b-zig # not in the folder where gcc once built, cmake would mix them
        more=(-DCMAKE_C_COMPILER="$zig/cc" -DCMAKE_CXX_COMPILER="$zig/c++" -DCMAKE_BUILD_WITH_INSTALL_RPATH=ON -DCMAKE_INSTALL_RPATH='$ORIGIN') lib=$work/libvulkan-stub.so
    fi
    cmake -S whisper -B $b "${common[@]}" "${more[@]}" -DBUILD_SHARED_LIBS=ON -DGGML_BACKEND_DL=ON -DGGML_CPU_ALL_VARIANTS=ON -DGGML_VULKAN=ON \
        -DVulkan_INCLUDE_DIR="$work/vulkan/include" -DVulkan_LIBRARY="$lib" -DVulkan_GLSLC_EXECUTABLE="$work/b-glslc/glslc/glslc" \
        -DSPIRV-Headers_DIR="$work/spirv-here/share/cmake/SPIRV-Headers" -DCMAKE_C_FLAGS="-ffile-prefix-map=$HOME=" -DCMAKE_CXX_FLAGS="-ffile-prefix-map=$HOME= -I$work/spirv-here/include" || return
    ninja -C $b -j$jobs whisper parakeet ggml-vulkan || return
    rm -rf "$to" && mkdir -p "$to" || return
    if [ $1 = windows ]; then
        cp $b/bin/{ggml,ggml-base,ggml-vulkan,libwhisper,libparakeet}.dll $(printf "$b/bin/ggml-cpu-%s.dll " $cpus) "$to/" && $host-clang++ "${cpp[@]}" -municode -static -o "$to/rustcut-speech.exe" \
            $(find $b -name 'lib*.dll.a') && llvm-strip "$to"/*.exe "$to"/*.dll
    else
        # by the names the programs ask for, links do not survive a zip
        cp -L $(printf "$b/bin/libggml-cpu-%s.so " $cpus) $b/bin/libggml-vulkan.so $b/bin/lib{ggml,ggml-base,whisper,parakeet}.so.1 "$to/" &&
            "$zig/c++" "${cpp[@]}" -o "$to/rustcut-speech" -L$b/bin -lwhisper -lparakeet -lggml -lggml-base \
                -Wl,-rpath,'$ORIGIN' && strip "$to"/*
    fi && cp whisper/LICENSE "$to/LICENSE.txt" || return
    # A library that asks for one nobody has is left out without a word, and then nothing listens
    local asks
    if [ $1 = windows ]; then
        asks=$(for f in "$to"/*.exe "$to"/*.dll; do llvm-readobj --coff-imports "$f" | sed -n 's/^  Name: //p'; done | sort -u |
            grep -viE '^(api-ms-win-crt-.*|kernel32|advapi32|vulkan-1|(lib)?(ggml|ggml-base|whisper|parakeet))\.dll$')
    else
        asks=$(fits_old 'lib(vulkan|ggml|ggml-base|whisper|parakeet)\.so\.1' "$to"/rustcut-speech "$to"/*.so*)
    fi
    [ -z "$asks" ] || { echo "not everybody has these: $asks"; return 1; }
}
for s in ${*:-windows linux}; do step $s build $s; done
du -sh "$out"/*
ls -la "$out"/*
