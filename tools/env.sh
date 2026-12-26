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
# Every test starts a few ffmpeg as well, 32 tests at once from several checkouts are too many again.
export RUST_TEST_THREADS=8

# this machine has other jobs: at most three builds at a time, the rest wait in line
cargo() {
    local i
    while :; do
        for i in 1 2 3; do
            exec 9> ~/rustcut/build-$i.lock
            if flock -n 9; then
                command cargo "$@" 9>&-
                local code=$?
                exec 9>&-
                return $code
            fi
        done
        exec 9>&-
        sleep 1
    done
}
export -f cargo
