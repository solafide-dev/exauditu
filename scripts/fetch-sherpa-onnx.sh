#!/usr/bin/env bash
# Fetches the prebuilt sherpa-onnx library for this system and checks it, before a build.
# The build would fetch the same file by itself, but without checking it. Run from the
# top of the repository. Change the checksums when the sherpa-onnx version changes: GitHub
# shows them on the release.
set -euo pipefail

VERSION=2.0.4

case "$(uname -s)-$(uname -m)" in
  Linux-x86_64)
    NAME=linux-x64-static-lib
    SHA256=26b2dcc7d07885bf3d0662c656bd6f8bdd24f83dad024fead68b1571aba052ed ;;
  Linux-aarch64)
    NAME=linux-aarch64-static-lib
    SHA256=c0bf26fb6bee71201992fed8b331d5788041f95c5a38697f10d4926787502916 ;;
  Darwin-arm64)
    NAME=osx-arm64-static-lib
    SHA256=9ad41dac6b0dec78a6750a494eb596c9eadce91e0f232bfe1b361b1ced7cd25e ;;
  Darwin-x86_64)
    NAME=osx-x64-static-lib
    SHA256=70a47de34c8a1708d80720940b3f197fefef690fd6837e1cbb1772527041a9a2 ;;
  MINGW*-x86_64 | MSYS*-x86_64)
    NAME=win-x64-static-MT-Release-lib
    SHA256=e20324f24f74efd6977b7b17bd21f0304e019c49f57f03fc81b40302c29a2be3 ;;
  *)
    echo "No checksum is known for this system; the build fetches the library itself."
    exit 0 ;;
esac

FILE="sherpa-onnx-v$VERSION-$NAME.tar.bz2"
DIR="${CARGO_TARGET_DIR:-target}/sherpa-onnx-prebuilt"
mkdir -p "$DIR"
if [ ! -f "$DIR/$FILE" ]; then
  curl -fsSL --retry 3 -o "$DIR/$FILE.part" \
    "https://github.com/k2-fsa/sherpa-onnx/releases/download/v$VERSION/$FILE"
  mv "$DIR/$FILE.part" "$DIR/$FILE"
fi
if command -v sha256sum >/dev/null; then SUM=(sha256sum); else SUM=(shasum -a 256); fi
if ! echo "$SHA256  $DIR/$FILE" | "${SUM[@]}" -c -; then
  rm -f "$DIR/$FILE"
  echo "The sherpa-onnx library is not the file expected." >&2
  exit 1
fi
# Unpack afresh from the file just checked.
rm -rf "${DIR:?}/sherpa-onnx-v$VERSION-$NAME"
