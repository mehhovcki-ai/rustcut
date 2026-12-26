#!/bin/bash
# Exercise tools/package.sh offline, with old build outputs and a small stand-in for Cargo.
set -eo pipefail
cd "$(dirname "$0")/.."
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
cp -R tools assets LICENSE "$tmp/"
cd "$tmp"
export HOME=$PWD
ff=$HOME/rustcut/ffmpeg-small
mkdir -p "$ff/bin" target/win/x86_64-pc-windows-gnullvm/dist target/dist fonts
echo 'version = "1.2.3-beta.1"' > Cargo.toml
echo windows > target/win/x86_64-pc-windows-gnullvm/dist/rustcut.exe
echo linux > target/dist/rustcut
echo ffmpeg > "$ff/LICENSE.txt"
for f in ffmpeg.exe ffprobe.exe extra.exe helper.dll {avcodec,avdevice,avfilter,avformat,avutil,swresample,swscale}-1.dll; do
    echo "$f" > "$ff/bin/$f"
done
for f in Hack-Regular UFL OFL emoji-icon-font-mit-license; do echo "$f notice" > "fonts/$f.txt"; done

# The release check must stop before Git without the full public key. Nothing can publish here.
mkdir offline src
for tool in dirname head tail sed grep mkdir cat rm; do ln -s "$(command -v "$tool")" offline/; done
printf '#!/bin/bash\necho dirty\necho called > git.called\nexit 1\n' > offline/git
printf '#!/bin/bash\nexit 1\n' > offline/curl
chmod +x offline/git offline/curl
echo 'const KEY: &str = "test-key";' > src/update.rs
echo test > partial.pub
echo > empty.pub
printf 'test-key\r\n' > full.pub
for key in missing empty partial full; do
    if PATH="$PWD/offline" RUSTCUT_SIGN_KEY="$PWD/$key.key" tools/release.sh </dev/null >log 2>&1; then exit 1; fi
    if [ "$key" = full ]; then test -f git.called; else test ! -f git.called; fi
done

# Stop at one failed download, even if the remaining background jobs succeed.
mkdir -p "$HOME/rustcut/ff"/{x264,x265,svt,dav1d,vpx,zimg,vpl,amf,nv,ffmpeg,lame}
if PATH="$PWD/offline:$PATH" tools/ffmpeg.sh >log 2>&1 || [ -f "$HOME/rustcut/ff/mingw.cmake" ]; then
    echo "ignored a failed ffmpeg download"
    exit 1
fi
work=$HOME/rustcut/ff
test -f "$work/git.called"
# A failed library build must stop before the ffmpeg step clears its old stamp.
mkdir "$work/zlib"
ln -s curl offline/make
touch "$work"/{headers,x264,x265,svt,dav1d,vpx,zimg,vpl,lame,ffmpeg}.done
if PATH="$PWD/offline" tools/ffmpeg.sh >log 2>&1 || [ ! -f "$work/ffmpeg.done" ]; then exit 1; fi
grep -q 'FAILED zlib' log

cat > offline/llvm-objdump <<'DUMP'
#!/bin/bash
if [ "$1" = -f ]; then
    echo "file format ${FORMAT:-coff-x86-64}"
else
    for lib in avcodec avdevice avfilter avformat avutil swresample swscale; do echo "DLL Name: $lib-1.dll"; done
fi
DUMP
chmod +x offline/llvm-objdump
export PATH="$PWD/offline:$PATH"
cargo() {
    case "$1" in
        build)
            local system=linux
            [[ "$*" == *windows* ]] && system=windows
            if [[ "$system" == "$FAIL" ]]; then echo "error: $system build failed"; return 1; fi
            echo Finished ;;
        metadata)
            echo '{"resolve":{"root":"r","nodes":[{"id":"r","deps":[{"pkg":"fonts","dep_kinds":[{"kind":null}]}]},{"id":"fonts","deps":[]}]},
                   "packages":[{"id":"fonts","name":"epaint_default_fonts","version":"1","license":"MIT","manifest_path":"./Cargo.toml","repository":null}]}' ;;
        *) return 1 ;;
    esac
}
export -f cargo
if ! command -v sha256sum >/dev/null; then # macOS
    sha256sum() { shasum -a 256 "$@"; }
    export -f sha256sum
fi

reject() {
    if FAIL=$1 tools/package.sh >log 2>&1 || [ -e dist/sha256.txt ]; then
        cat log
        echo "packaged despite $1"
        exit 1
    fi
}
reject windows
reject linux
for missing in ffmpeg.exe ffprobe.exe avcodec-1.dll; do
    mv "$ff/bin/$missing" .
    reject "$missing"
    mv "$missing" "$ff/bin/"
done

echo stale > "$ff/bin/avcodec-2.dll"
reject duplicate
mv "$ff/bin/avcodec-1.dll" .
reject wrong-version
mv "$ff/bin/avcodec-2.dll" .
mv avcodec-1.dll "$ff/bin/"
FORMAT=pei-i386 reject wrong-architecture
: > "$ff/bin/ffprobe.exe"
reject empty
echo ffprobe.exe > "$ff/bin/ffprobe.exe"
tools/package.sh
cd dist
sha256sum -c sha256.txt
python3 -I - <<'PY'
import tarfile, zipfile

w = 'rustcut-1.2.3-beta.1-windows'
with zipfile.ZipFile(w + '.zip') as z:
    assert z.testzip() is None
    files = ['rustcut.exe', 'ffmpeg.exe', 'ffprobe.exe', 'LICENSE.txt', 'licences.txt', 'fonts-license.txt',
             'ffmpeg-license.txt', 'ffmpeg-build.txt', 'ffmpeg-readme.txt', 'helper.dll']
    files += [lib + '-1.dll' for lib in ('avcodec', 'avdevice', 'avfilter', 'avformat', 'avutil', 'swresample', 'swscale')]
    assert sorted(z.namelist()) == sorted(w + '/' + f for f in files)
    assert z.read(w + '/rustcut.exe') == b'windows\n'
    assert b'UFL notice' in z.read(w + '/licences.txt')
l = 'rustcut-1.2.3-beta.1-linux'
with tarfile.open(l + '.tar.gz') as t:
    assert t.extractfile(l + '/rustcut').read() == b'linux\n'
    assert b'Hack-Regular notice' in t.extractfile(l + '/licences.txt').read()
PY
