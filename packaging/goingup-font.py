#!/usr/bin/env python3
"""Generate CP437 glyph masks from the freely licensed DejaVu Sans Mono font."""
import sys
from PIL import Image, ImageDraw, ImageFont
font = ImageFont.truetype(sys.argv[1],13)
low = "\0☺☻♥♦♣♠•◘○◙♂♀♪♫☼►◄↕‼¶§▬↨↑↓→←∟↔▲▼"
masks = bytearray()
for code in range(256):
    ch = low[code] if code < 32 else "⌂" if code == 127 else bytes([code]).decode("cp437")
    im = Image.new("L",(8,16))
    draw = ImageDraw.Draw(im)
    if ch in "█▄▀▌▐":
        areas={"█":(0,0,7,15),"▄":(0,8,7,15),"▀":(0,0,7,7),"▌":(0,0,3,15),"▐":(4,0,7,15)}
        draw.rectangle(areas[ch],fill=255)
    elif ch in "░▒▓":
        bayer=((0,2),(3,1))
        threshold="░▒▓".index(ch)+1
        for y in range(16):
            for x in range(8):
                if bayer[y%2][x%2]<threshold: im.putpixel((x,y),255)
    elif ch != "\0":
        # Join box-drawing glyphs edge-to-edge; preserve the glyph's own design.
        if 0xB3 <= code <= 0xDA:
            big=Image.new("L",(10,16))
            ImageDraw.Draw(big).text((0,13),ch,font=ImageFont.truetype(sys.argv[1],16),anchor="ls",fill=255)
            im=big.resize((8,16),Image.Resampling.LANCZOS)
        else:
            draw.text((0,13),ch,font=font,anchor="ls",fill=255)
    masks+=im.tobytes()
open(sys.argv[2],"wb").write(masks)
