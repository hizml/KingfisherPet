#!/usr/bin/env bash
# macOS 本机构建 Windows 套件需使用 sips 与 iconutil。
set -eu
cd "$(dirname "$0")/../.."
src=Resources/FluffIcon.png
dest=windows/src-tauri/icons
temp="$(mktemp -d)"
icons="$temp/Fluff.iconset"
mkdir -p "$icons"
for n in 16 32 128 256 512; do
 sips -z "$n" "$n" "$src" --out "$icons/icon_${n}x${n}.png" >/dev/null
 sips -z "$((n*2))" "$((n*2))" "$src" --out "$icons/icon_${n}x${n}@2x.png" >/dev/null
done
iconutil -c icns "$icons" -o "$dest/icon.icns"
cp "$icons/icon_256x256.png" "$dest/icon.png"
python3 - "$icons" "$dest/icon.ico" <<'PY'
import sys,struct
from pathlib import Path
folder=Path(sys.argv[1])
parts=[(n,(folder/f'icon_{n}x{n}.png').read_bytes()) for n in (16,32,128,256)]
header=struct.pack('<HHH',0,1,len(parts))
data=b''
for n,png in parts:
    header+=struct.pack('<BBBBHHII',n%256,n%256,0,0,1,32,len(png),6+16*len(parts)+len(data))
    data+=png
Path(sys.argv[2]).write_bytes(header+data)
PY
