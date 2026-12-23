#!/usr/bin/env python3
"""Minimal upstream adapter: framebuffer sink, focus reset, no third-party title font."""
from pathlib import Path
def replace(path,old,new):
    p=Path(path); text=p.read_text()
    assert text.count(old)==1, (path,old)
    p.write_text(text.replace(old,new))
replace("internal/ui/app.go","\tTerm     term.Term","\tFrame func(*screen.Screen) error\n\tTerm     term.Term")
replace("internal/ui/app.go","func (a *App) flush() {","""func (a *App) flush() {
    if a.cfg.Frame != nil {
        if err := a.cfg.Frame(a.scr); err != nil {
            a.logf("frame: %v",err)
            a.quit=true
        }
        return
    }""")
replace("internal/term/input.go","\tDisconnect bool","\tCancelInput bool\n\tDisconnect bool")
replace("internal/ui/input.go","\tswitch {\n\tcase ev.Resize:","""\tswitch {
    case ev.CancelInput:
        a.dragging, a.dragKbd, a.panning, a.hoverOK = false,false,false,false
        a.ghost.valid = false
        return
\tcase ev.Resize:""")
p=Path("internal/ui/splash.go");s=p.read_text().replace('\n\t"simtower/internal/tdf"','')
start=s.index("var splashFont")
end=s.index("// splashOrigin",start)
s=s[:start]+s[end:]
start=s.index("\tif splashFont != nil {")
end=s.index('\n\ttag :=',start)
s=s[:start]+'\ta.put(ox+33, oy+5, "TOWER  BUILDER", 15, skyBlue)'+s[end:]
p.write_text(s)
