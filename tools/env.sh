# build environment on the build machine, sourced by remote.sh
t=~/rustcut/tools
export RUSTUP_HOME=$t/rustup CARGO_HOME=$t/cargo CARGO_BUILD_JOBS=12 CARGO_TERM_COLOR=never
export PATH=$t/cargo/bin:$t/llvm-mingw-20261202-ucrt-ubuntu-22.04-x86_64/bin:$PATH
export CARGO_TARGET_X86_64_PC_WINDOWS_GNULLVM_LINKER=x86_64-w64-mingw32-clang
