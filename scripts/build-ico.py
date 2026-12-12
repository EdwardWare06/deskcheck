"""Assemble a Windows .ico from PNG files, one per size.

`tauri icon` makes every size by scaling one image down, which blurs fine
detail at 16-24 px. This lets the small sizes come from a simpler drawing.

    python scripts/build-ico.py out.ico 16.png 24.png 32.png ...

ICO entries may hold PNG data directly (Windows Vista and later).
"""

import struct
import sys


def png_size(data: bytes) -> tuple[int, int]:
    if data[:8] != b"\x89PNG\r\n\x1a\n":
        raise ValueError("not a PNG file")
    return struct.unpack(">II", data[16:24])


def main() -> None:
    out, *inputs = sys.argv[1:]
    images = []
    for path in inputs:
        with open(path, "rb") as f:
            data = f.read()
        w, h = png_size(data)
        if w != h or w > 256:
            raise ValueError(f"{path}: icons must be square and at most 256 px")
        images.append((w, data))
    images.sort(key=lambda i: i[0])

    header = struct.pack("<HHH", 0, 1, len(images))
    offset = 6 + 16 * len(images)
    entries, payload = b"", b""
    for size, data in images:
        dim = 0 if size == 256 else size  # 0 means 256 in the ICO format
        entries += struct.pack("<BBBBHHII", dim, dim, 0, 0, 1, 32, len(data), offset)
        payload += data
        offset += len(data)
    with open(out, "wb") as f:
        f.write(header + entries + payload)


if __name__ == "__main__":
    main()
