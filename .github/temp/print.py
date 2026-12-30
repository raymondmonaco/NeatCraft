# Temporary: prints small copies of the pictures into the log.
import base64, glob, io, os, sys
from PIL import Image
for d in sys.argv[1:]:
    for f in sorted(glob.glob(d + "/*.png")):
        im = Image.open(f).convert("RGB"); im.thumbnail((1000, 1000)); b = io.BytesIO(); im.save(b, "JPEG", quality=62)
        s = base64.b64encode(b.getvalue()).decode(); n = d.strip("/").replace("/", "_") + "_" + os.path.basename(f)[:-4]
        for i in range(0, len(s), 4000): print("@@IMG", n, s[i:i + 4000])
