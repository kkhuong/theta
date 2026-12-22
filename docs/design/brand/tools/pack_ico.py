# pack_ico.py OUT.ico IN1.png IN2.png ... : an ICO holding PNG images (every browser and Windows Vista+ read these)
import struct, subprocess, sys
out, ins = sys.argv[1], sys.argv[2:]
imgs = []
for p in ins:
    data = open(p, 'rb').read()
    assert data[:8] == b'\x89PNG\r\n\x1a\n', p
    w, h = struct.unpack('>II', data[16:24])
    imgs.append((w, h, data))
head = struct.pack('<HHH', 0, 1, len(imgs))
offset = 6 + 16 * len(imgs)
entries, blobs = b'', b''
for w, h, data in imgs:
    entries += struct.pack('<BBBBHHII', w % 256, h % 256, 0, 0, 1, 32, len(data), offset + len(blobs))
    blobs += data
open(out, 'wb').write(head + entries + blobs)
print(out, [(w, h) for w, h, _ in imgs])
