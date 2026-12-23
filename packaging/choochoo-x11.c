// Independent X11 framebuffer/input bridge for Audrune's isolated game display.
#include <X11/Xlib.h>
#include <X11/Xutil.h>
#include <X11/keysym.h>
#include <X11/extensions/XTest.h>
#include <stdint.h>
#include <stdlib.h>

typedef struct { Display *display; Window root; unsigned mods; unsigned char held[256]; } Capture;
Capture *capture_open(const char *name) {
    Display *d = XOpenDisplay(name);
    if (!d) return NULL;
    int a,b,c,e;
    if (!XTestQueryExtension(d,&a,&b,&c,&e)) { XCloseDisplay(d); return NULL; }
    Capture *cap = calloc(1,sizeof *cap);
    if (!cap) { XCloseDisplay(d); return NULL; }
    cap->display=d; cap->root=DefaultRootWindow(d);
    XSetInputFocus(d,PointerRoot,RevertToPointerRoot,CurrentTime);
    XFlush(d);
    return cap;
}
void capture_close(Capture *c) { if(c){ XCloseDisplay(c->display); free(c); } }
static int channel(unsigned long pixel,unsigned long mask) {
    if (!mask) return 0;
    while (!(mask & 1)) { mask >>= 1; pixel >>= 1; }
    return (int)(((pixel & mask)*255)/mask);
}
int capture_frame(Capture *c, unsigned char *rgb, int w, int h) {
    XImage *im=XGetImage(c->display,c->root,0,0,w,h,AllPlanes,ZPixmap);
    if (!im) return 0;
    // Common 24-bit depth / 32-bit little endian framebuffer fast path.
    if (im->bits_per_pixel==32 && im->byte_order==LSBFirst &&
        im->red_mask==0xff0000 && im->green_mask==0xff00 && im->blue_mask==0xff) {
        for (int y=0;y<h;y++) {
            const unsigned char *p=(const unsigned char *)im->data + y*im->bytes_per_line;
            for (int x=0;x<w;x++,p+=4) { *rgb++=p[2]; *rgb++=p[1]; *rgb++=p[0]; }
        }
    } else {
        for (int y=0;y<h;y++) for(int x=0;x<w;x++){
            unsigned long p=XGetPixel(im,x,y);
            *rgb++=channel(p,im->red_mask); *rgb++=channel(p,im->green_mask); *rgb++=channel(p,im->blue_mask);
        }
    }
    XDestroyImage(im);
    return 1;
}
static void set_mods(Capture *c,unsigned mods) {
    const KeySym keys[]={XK_Shift_L,XK_Control_L,XK_Alt_L};
    for (int i=0;i<3;i++) if ((c->mods^mods)&(1u<<i)) {
        KeyCode k=XKeysymToKeycode(c->display,keys[i]);
        if(k) XTestFakeKeyEvent(c->display,k,(mods&(1u<<i))!=0,CurrentTime);
    }
    c->mods=mods;
}
void capture_event(Capture *c, unsigned op, unsigned button, unsigned x, unsigned y, unsigned mods) {
    Display *d=c->display;
    if(op==0) {
        // Unconditionally release buttons/modifiers when terminal focus is lost.
        for(unsigned b=1;b<=3;b++) XTestFakeButtonEvent(d,b,False,CurrentTime);
        for (unsigned k=8;k<256;k++) if(c->held[k]) {
            XTestFakeKeyEvent(d,k,False,CurrentTime); c->held[k]=0;
        }
        set_mods(c,0);
    } else if(op==6 || op==7) {
        set_mods(c,mods);
        KeyCode code=XKeysymToKeycode(d,(KeySym)(x|(y<<16)));
        if(code && c->held[code] != (op==6)) {
            XTestFakeKeyEvent(d,code,op==6,CurrentTime);
            c->held[code]=(op==6);
        }
    } else if(op==5) {
        set_mods(c,mods);
        KeySym symbol=(KeySym)(x|(y<<16));
        KeyCode code=XKeysymToKeycode(d,symbol);
        if(code) { XTestFakeKeyEvent(d,code,True,CurrentTime); XTestFakeKeyEvent(d,code,False,CurrentTime); }
        set_mods(c,0);
    } else {
        set_mods(c,mods);
        XTestFakeMotionEvent(d,DefaultScreen(d),x,y,CurrentTime);
        if(op==2 || op==3) XTestFakeButtonEvent(d,button,op==2,CurrentTime);
        if(op==4) { XTestFakeButtonEvent(d,button,True,CurrentTime); XTestFakeButtonEvent(d,button,False,CurrentTime); }
    }
    XFlush(d);
}
