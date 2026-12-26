# build environment on the build machine, sourced by remote.sh
t=~/rustcut/tools
export RUSTUP_HOME=$t/rustup CARGO_HOME=$t/cargo CARGO_BUILD_JOBS=8 CARGO_TERM_COLOR=never
export PATH=$t/cargo/bin:$t/llvm-mingw-20261202-ucrt-ubuntu-22.04-x86_64/bin:$PATH
# llvmpipe starts a thread for every core in every program, ffmpeg included, until the machine has none left
export LP_NUM_THREADS=2
export CARGO_TARGET_X86_64_PC_WINDOWS_GNULLVM_LINKER=x86_64-w64-mingw32-clang

# There is no graphics card here, and what stands in for one starts 32 threads in every program that asks, ffmpeg too.
# With several builds at a time the machine ran out of threads, then ffmpeg froze and tests failed at random.
export LP_NUM_THREADS=2
# Every test starts a few ffmpeg as well, 32 tests at once from several checkouts are too many again, and so were 8.
export RUST_TEST_THREADS=5

# cargo waits in line, see tools/queue/cargo
export PATH=$PWD/tools/queue:$PATH
