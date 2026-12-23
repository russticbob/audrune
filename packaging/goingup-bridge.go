// Audrune's bridge to the upstream terminal game's public Model/UI interfaces.
// The actual simulation and UI come from sim-tower-terminal.
package main

import (
    "bytes"
    _ "embed"
    "encoding/binary"
    "io"
    "log"
    "os"
    "os/signal"
    "path/filepath"
    "syscall"

    "simtower/internal/screen"
    "simtower/internal/term"
    "simtower/internal/ui"
)

//go:embed glyphs.bin
var glyphs []byte

const cols, rows = 80, 30
const cellW, cellH = 8, 16
const width, height = cols*cellW, rows*cellH

var palette = [16][3]byte{
    {0,0,0}, {0,0,170}, {0,170,0}, {0,170,170},
    {170,0,0}, {170,0,170}, {170,85,0}, {170,170,170},
    {85,85,85}, {85,85,255}, {85,255,85}, {85,255,255},
    {255,85,85}, {255,85,255}, {255,255,85}, {255,255,255},
}

func render(w io.Writer) func(*screen.Screen) error {
    pixels := make([]byte, width*height*3)
    last := make([]byte, len(pixels))
    first := true
    return func(s *screen.Screen) error {
        for y := 0; y < rows; y++ {
            for x := 0; x < cols; x++ {
                c := s.Get(x,y)
                bg, fg := palette[c.Bg&15], palette[c.Fg&15]
                for j := 0; j < cellH; j++ {
                    for i := 0; i < cellW; i++ {
                        v := int(glyphs[int(c.Ch)*cellW*cellH+j*cellW+i])
                        off := ((y*cellH+j)*width+x*cellW+i)*3
                        for k:=0; k<3; k++ {
                            pixels[off+k] = byte((int(bg[k])*(255-v)+int(fg[k])*v)/255)
                        }
                    }
                }
            }
        }
        if !first && bytes.Equal(last,pixels) {return nil}
        first = false
        var hdr [8]byte
        binary.LittleEndian.PutUint32(hdr[:4], width)
        binary.LittleEndian.PutUint32(hdr[4:], height)
        if _,err:=w.Write(hdr[:]);err!=nil{return err}
        if _,err:=w.Write(pixels);err!=nil{return err}
        copy(last,pixels)
        return nil
    }
}

func readEvents(r io.Reader, events chan<- term.Event) {
    defer close(events)
    held := 3
    var p [8]byte
    for {
        if _,err:=io.ReadFull(r,p[:]);err!=nil {return}
        x,y:=int(binary.LittleEndian.Uint16(p[2:4])),int(binary.LittleEndian.Uint16(p[4:6]))
        e:=term.Event{Shift:p[6]&1!=0,Ctrl:p[6]&2!=0,Alt:p[6]&4!=0}
        switch p[0] {
        case 0:
            held=3
            e.CancelInput=true
        case 1,2,3,4:
            e.Mouse=true
            e.MX=min(x/cellW+1,cols)
            e.MY=min(y/cellH+1,rows)
            if p[0]==1 {
                e.MKind=term.MouseMotion; e.Button=held
            } else if p[0]==2 && p[1]>=1 && p[1]<=3 {
                held=int(p[1])-1; e.Button=held; e.MKind=term.MousePress
            } else if p[0]==3 && p[1]>=1 && p[1]<=3 {
                e.Button=int(p[1])-1; e.MKind=term.MouseRelease; held=3
            } else if p[0]==4 && p[1]>=4 && p[1]<=7 {
                e.Button=3
                if p[1]==4 || p[1]==6 {e.MKind=term.MouseWheelUp} else {e.MKind=term.MouseWheelDown}
                if p[1]>=6 {e.Shift=true}
            } else {continue}
        case 5:
            key:=uint32(x)|uint32(y)<<16
            switch key {
            case 0xff1b:e.Kind=term.KeyEsc
            case 0xff0d:e.Kind=term.KeyEnter
            case 0xff08:e.Kind=term.KeyBackspace
            case 0xff51:e.Kind=term.KeyLeft
            case 0xff52:e.Kind=term.KeyUp
            case 0xff53:e.Kind=term.KeyRight
            case 0xff54:e.Kind=term.KeyDown
            case 0xffff:e.Kind=term.KeyDelete
            case 0xff50:e.Kind=term.KeyHome
            case 0xff57:e.Kind=term.KeyEnd
            case 0xff55:e.Kind=term.KeyPgUp
            case 0xff56:e.Kind=term.KeyPgDn
            case 0xff09:e.Kind=term.KeyTab
            default:
                if key>=32 && key<=126 {e.Kind=term.KeyChar;e.Ch=byte(key)} else {continue}
            }
        default:continue
        }
        events<-e
    }
}

func main() {
    logger:=log.New(os.Stderr,"goingup: ",log.LstdFlags)
    if len(os.Args)!=2 || len(glyphs)!=256*cellW*cellH {logger.Fatal("missing state directory or glyphs")}
    state:=os.Args[1]
    if err:=os.MkdirAll(state,0700);err!=nil {logger.Fatal(err)}
    lock,err:=os.OpenFile(filepath.Join(state,"session.lock"),os.O_CREATE|os.O_RDWR,0600)
    if err!=nil {logger.Fatal(err)}
    defer lock.Close()
    if err=syscall.Flock(int(lock.Fd()),syscall.LOCK_EX|syscall.LOCK_NB);err!=nil {logger.Fatal("another tower session is already running")}
    path:=filepath.Join(state,"tower.json")
    launcher:=&ui.Launcher{
        SaveInfo:ui.SaveSummary(path),
        Continue:func()(ui.Model,error){return ui.LoadSimModel(path)},
        NewGame:func()(ui.Model,error){m:=ui.NewSimModel("audrune","Audrune Tower",path);return m,m.Save()},
        Demo:func()ui.Model{return ui.NewDemo()},
    }
    // EOF from Audrune saves and exits. SIGTERM also closes the input pipe.
    signals:=make(chan os.Signal,1)
    signal.Notify(signals,syscall.SIGINT,syscall.SIGTERM)
    defer signal.Stop(signals)
    go func(){<-signals;os.Stdin.Close()}()
    events:=make(chan term.Event,256)
    go readEvents(os.Stdin,events)
    ui.New(ui.Config{Cols:cols,Rows:rows,Player:"Audrune",SavePath:path,Logger:logger,
        Model:ui.NewDemo(),Launcher:launcher,Events:events,Frame:render(os.Stdout),Version:"Audrune"}).Run()
}
