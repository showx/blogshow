#!/bin/bash
# Build a locally signed application for the current Mac.
set -euo pipefail
cd "$(dirname "$0")/.."
cargo build --release --locked --target-dir target
version=$(awk -F '"' '/^version =/ {print $2; exit}' Cargo.toml)
destination="target/release/blogshow.app"
# Keep both renames on the same filesystem. Never write into a running bundle.
temp=$(mktemp -d "target/release/.blogshow-package.XXXXXXXX")
app="$temp/blogshow.app"
previous="$temp/previous.app"
installed=false

cleanup_package() {
    local status=$?
    trap - EXIT
    trap '' HUP INT TERM
    if [[ "$installed" == false && ( -e "$previous" || -L "$previous" ) ]]; then
        # An interrupted rename may already have put something at the destination.
        # Preserve the backup if restoring it would overwrite another bundle.
        if [[ -e "$destination" || -L "$destination" ]] || ! mv "$previous" "$destination"; then
            printf '无法自动恢复，旧版应用保留在 %s\n' "$PWD/$previous" >&2
            exit 1
        fi
    fi
    rm -rf "$temp"
    exit "$status"
}
trap cleanup_package EXIT
trap 'exit 129' HUP
trap 'exit 130' INT
trap 'exit 143' TERM

mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources" "$temp/app.iconset"
cp target/release/blogshow "$app/Contents/MacOS/"
sips -s format png scripts/mac-icon.svg --out "$temp/icon.png" >/dev/null
for size in 16 32 128 256 512; do
    sips -z "$size" "$size" "$temp/icon.png" --out "$temp/app.iconset/icon_${size}x${size}.png" >/dev/null
    twice=$((size*2))
    sips -z "$twice" "$twice" "$temp/icon.png" --out "$temp/app.iconset/icon_${size}x${size}@2x.png" >/dev/null
done
iconutil -c icns "$temp/app.iconset" -o "$app/Contents/Resources/app.icns"
cat > "$app/Contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<plist version="1.0">
<dict>
  <key>CFBundleExecutable</key><string>blogshow</string>
  <key>CFBundleIdentifier</key><string>io.github.showx.blogshow</string>
  <key>CFBundleName</key><string>blogshow</string>
  <key>CFBundleIconFile</key><string>app</string>
  <key>CFBundleShortVersionString</key><string>$version</string>
  <key>CFBundleVersion</key><string>$version</string>
  <key>CFBundlePackageType</key><string>APPL</string>
  <key>CFBundleDevelopmentRegion</key><string>zh_CN</string>
  <key>NSHighResolutionCapable</key><true/>
</dict>
</plist>
PLIST
plutil -lint "$app/Contents/Info.plist" >/dev/null
codesign --force --sign - "$app"
codesign --verify --strict "$app"

if [[ -e "$destination" || -L "$destination" ]]; then
    mv "$destination" "$previous"
fi
if [[ -e "$destination" || -L "$destination" ]]; then
    printf '打包目标已被占用，停止安装。\n' >&2
    exit 1
fi
mv "$app" "$destination"
installed=true
echo "$PWD/$destination"
