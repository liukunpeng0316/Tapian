#!/bin/zsh
set -eu
cd "${0:A:h}"
check=0
package=0
for arg in "$@"; do
  case "$arg" in
    --check) check=1 ;;
    --package) package=1 ;;
    *) print -u2 "用法：./build.command [--check] [--package]"; exit 2 ;;
  esac
done
if ! command -v cargo >/dev/null && [[ -x .tools/cargo/bin/cargo ]]; then
  export CARGO_HOME="$PWD/.tools/cargo" RUSTUP_HOME="$PWD/.tools/rustup" PATH="$PWD/.tools/cargo/bin:$PATH"
fi
cargo test
cargo build --release
app="build/拓片.app"
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"
cp macos/Info.plist "$app/Contents/"
cp LICENSE "$app/Contents/Resources/LICENSE"
trials=(macos/Trials/*.swift(N))
{
  print 'let trials: [Trial] = ['
  for file in "${trials[@]}"; do print "    ${file:t:r}(),"; done
  print ']'
} > build/TrialList.swift
arch=$(uname -m)
compile=(-O -target "$arch-apple-macos14.0" -import-objc-header macos/Core.h macos/main.swift macos/MemoryMonitor.swift macos/UpdateCheck.swift macos/Trial.swift build/TrialList.swift "${trials[@]}" -L target/release -lsnapcore)
if (( check )); then
  swiftc "${compile[@]}" -D SHIPING_REGRESSION tests/Regression.swift tests/ReleaseUpdateChecks.swift -o build/RegressionChecks
  build/RegressionChecks
fi
swiftc "${compile[@]}" -o "$app/Contents/MacOS/ShiPing"
# Keep the same certificate across local builds so macOS can match privacy grants.
signer="${commands[rcodesign]:-$PWD/.tools/rcodesign}"
if [[ ! -x "$signer" ]]; then
  print -u2 "构建需要 rcodesign，请安装到 PATH 或 .tools/rcodesign。"
  exit 1
fi
identity="$HOME/Library/Application Support/拾屏/Signing"
if [[ ! -e "$identity/local.key" && ! -e "$identity/local.crt" ]]; then
  (
    umask 077
    mkdir -p "$identity"
    "$signer" generate-self-signed-certificate --person-name "ShiPing Local Development" \
      --validity-days 3650 --pem-filename "$identity/local"
  )
fi
fingerprint=$(openssl x509 -in "$identity/local.crt" -noout -fingerprint -sha1 | cut -d= -f2 | tr -d :)
requirement="identifier \"local.shiping.capture\" and certificate leaf = H\"$fingerprint\""
csreq -r "=$requirement" -b build/local-signing.req
"$signer" sign --timestamp-url none --pem-source "$identity/local.key" --pem-source "$identity/local.crt" \
  --code-requirements-file build/local-signing.req "$app"
codesign --verify --strict -R="$requirement" "$app"
if (( package )); then
  version=$(/usr/libexec/PlistBuddy -c 'Print :CFBundleShortVersionString' "$app/Contents/Info.plist")
  archive="build/Tapian-${version}-macOS-${arch}.zip"
  staging=$(mktemp -d build/.package.XXXXXX)
  trap 'rm -rf -- "$staging"' EXIT
  ditto -c -k --norsrc --noextattr --noacl --keepParent "$app" "$staging/package.zip"
  ditto -x -k "$staging/package.zip" "$staging/unpacked"
  codesign --verify --strict -R="$requirement" "$staging/unpacked/拓片.app"
  diff -qr "$app" "$staging/unpacked/拓片.app"
  mv -f "$staging/package.zip" "$archive"
  print -r -- "$archive"
fi
