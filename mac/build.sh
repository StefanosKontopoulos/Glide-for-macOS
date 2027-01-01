#!/bin/sh
# Builds Glide.app into mac/build. Needs Rust and Apple's command line tools.
#   sh mac/build.sh            builds it
#   sh mac/build.sh release    builds it for every Mac and packs it into mac/build/Glide-<version>.dmg and .zip
#   sh mac/build.sh install    also puts it into the Applications folder and starts it
#   sh mac/build.sh install --quiet    the same, without opening the settings the first time
set -e
cd "$(dirname "$0")"
export PATH="$PATH:$HOME/.cargo/bin:/opt/homebrew/opt/rustup/bin"
version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
# keep this computer's folder names out of the programs
export RUSTFLAGS="--remap-path-prefix=$HOME=~"
export MACOSX_DEPLOYMENT_TARGET=14.0
programs=target/release
if [ "$1" = release ]; then
  programs=target/universal
  mkdir -p $programs
  for chip in aarch64 x86_64; do cargo build --locked --release --bins --target $chip-apple-darwin; done
  for name in Glide GlidePanel; do
    lipo -create target/aarch64-apple-darwin/release/$name target/x86_64-apple-darwin/release/$name -output $programs/$name
  done
else
  cargo build --locked --release --bins
fi

app=build/Glide.app
panel=$app/Contents/Helpers/GlidePanel.app
rm -rf "$app"
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources" "$panel/Contents/MacOS" "$panel/Contents/Resources"
cp $programs/Glide "$app/Contents/MacOS/"
cp $programs/GlidePanel "$panel/Contents/MacOS/"
cp ../LICENSE ../assets/Onest-OFL.txt "$app/Contents/Resources/"

icon=$(mktemp -d)/Glide.iconset
mkdir -p "$icon"
for size in 16 32 128 256 512; do
  sips -z $size $size ../docs/icon.png --out "$icon/icon_${size}x$size.png" >/dev/null
  sips -z $((size * 2)) $((size * 2)) ../docs/icon.png --out "$icon/icon_${size}x$size@2x.png" >/dev/null
done
iconutil -c icns "$icon" -o "$app/Contents/Resources/Glide.icns"
cp "$app/Contents/Resources/Glide.icns" "$panel/Contents/Resources/"
rm -rf "$(dirname "$icon")"

plist() { # file, program, name, identifier
  cat > "$1" <<END
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
  <key>CFBundleExecutable</key><string>$2</string>
  <key>CFBundleName</key><string>$3</string>
  <key>CFBundleDisplayName</key><string>$3</string>
  <key>CFBundleIdentifier</key><string>$4</string>
  <key>CFBundleIconFile</key><string>Glide</string>
  <key>CFBundlePackageType</key><string>APPL</string>
  <key>CFBundleShortVersionString</key><string>$version</string>
  <key>CFBundleVersion</key><string>$version</string>
  <key>LSMinimumSystemVersion</key><string>14.0</string>
  <key>LSUIElement</key><true/>
  <key>LSAppNapIsDisabled</key><true/>
  <key>NSHighResolutionCapable</key><true/>
  <key>NSSupportsAutomaticGraphicsSwitching</key><true/>
  <key>NSHumanReadableCopyright</key><string>MIT licence. Glide by fr4gout.</string>
</dict></plist>
END
}
plist "$app/Contents/Info.plist" Glide Glide app.glide.mac
plist "$panel/Contents/Info.plist" GlidePanel Glide app.glide.mac.panel

# a signature without a name: all that macOS asks of an app that was built on it. After a download it asks the owner first
codesign --force --sign - "$panel"
codesign --force --sign - "$app"
codesign --verify --strict --deep "$app"
du -sh "$app" | cut -f1

if [ "$1" = release ]; then
  name=Glide-$version
  rm -rf build/disk build/$name.dmg build/$name.zip
  mkdir build/disk
  cp -R "$app" build/disk/
  ln -s /Applications build/disk/Applications
  hdiutil create -quiet -volname Glide -srcfolder build/disk -format UDZO -ov build/$name.dmg
  rm -rf build/disk
  ditto -c -k --keepParent "$app" build/$name.zip
  echo "$version" > build/latest.txt # what running copies look for
  (cd build && shasum -a 256 $name.dmg $name.zip > SHA256SUMS.txt && cat SHA256SUMS.txt)
fi

if [ "$1" = install ]; then
  to=/Applications
  [ -w "$to" ] || to="$HOME/Applications"
  mkdir -p "$to"
  pkill -x GlidePanel || true
  pkill -x Glide || true
  rm -rf "$to/Glide.app"
  cp -R "$app" "$to/"
  open -g "$to/Glide.app" --args $2
  echo "Glide is in $to and running: look for its icon in the menu bar."
fi
