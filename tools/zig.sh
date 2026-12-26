# Compilers for what goes into the Linux download, sourced by ffmpeg.sh, speech.sh and package.sh.
# A program made with the compiler of the build machine asks for a glibc as new as the one there, and does not even start on
# an older system. zig is clang with the names of every glibc in it, so what it makes runs from 2.28 (2018) on: Ubuntu 20.04,
# Debian 10, Fedora 29, RHEL 8 and everything newer. Its libc++ is linked in.
old_glibc=2.28
zig=~/rustcut/tools/zig-0.17.1
if [ ! -x "$zig/c++" ]; then
    (
        cd ~/rustcut/tools
        curl -sSfL -o zig.tar.xz https://ziglang.org/download/0.17.1/zig-x86_64-linux-0.17.1.tar.xz
        echo "3581863e3cbcfd0fce0efc682ce7e9e93da96668a977791d356a26d2a7e9b17a  zig.tar.xz" | sha256sum -c --quiet
        rm -rf zig-0.17.1 zig-x86_64-linux-0.17.1 && tar xf zig.tar.xz && rm zig.tar.xz && mv zig-x86_64-linux-0.17.1 zig-0.17.1
        # Programs want one word for the compiler. meson only knows the linker by the name it has without zig, and when it asks for
        # the macros zig forgets to take the version off the target. What zig is stricter with than others is switched off
        for c in cc c++; do
            cat > zig-0.17.1/$c <<X
#!/bin/sh
v=.$old_glibc
case " \$* " in
    *" -Wl,--version "*) echo "LLD 21.0.0 (compatible with GNU linkers)"; exit ;;
    *" -dM "*) v= ;;
esac
exec "$zig/zig" $c -target x86_64-linux-gnu\$v -fno-sanitize=undefined -Wno-error=date-time "\$@"
X
            chmod +x zig-0.17.1/$c
        done
    )
fi

# Says what is wrong with finished programs and libraries: names of a newer glibc, libraries that not everybody has, folders of
# the build machine. The first argument is a pattern of the libraries that come along or may be missing.
fits_old() {
    local with=$1 bad=0 f new asks; shift
    for f in "$@"; do
        # a weak name may be missing, the program looks and goes without
        new=$(objdump -T "$f" | awk '/UND/ && $2 != "w"' | grep -oE 'GLIBC_2\.[0-9]+' | sort -Vu | tail -1 || true)
        [ "$(printf 'GLIBC_%s\n%s\n' $old_glibc "$new" | sort -V | tail -1)" = GLIBC_$old_glibc ] || { echo "$f asks for $new"; bad=1; }
        asks=$(readelf -d "$f" | sed -n 's/.*(NEEDED).*\[\(.*\)\]/\1/p' | grep -vE "^((lib(c|m|dl|rt|pthread)|ld-linux-x86-64)\.so\.[0-9]|$with)$" || true)
        [ -z "$asks" ] || { echo "$f asks for" $asks; bad=1; }
        ! grep -qaF "$HOME" "$f" || { echo "$f names a folder of this machine"; bad=1; }
    done
    return $bad
}
