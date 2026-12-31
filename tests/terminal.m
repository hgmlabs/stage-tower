#import "../src-tauri/native/screen.h"
#include <arpa/inet.h>
#include <assert.h>
#include <errno.h>
#include <fcntl.h>
#include <unistd.h>

bool towerTerminalAttach(void *, const char *, NSRect, int, int);
void towerTerminalResize(const char *, NSRect);
void towerTerminalHide(const char *);
void towerTerminalRemove(const char *);

static void pumpUntil(BOOL (^done)(void)) {
    NSDate *deadline = [NSDate dateWithTimeIntervalSinceNow:2];
    while (!done()) {
        assert(deadline.timeIntervalSinceNow > 0);
        [NSRunLoop.mainRunLoop runUntilDate:[NSDate dateWithTimeIntervalSinceNow:0.005]];
    }
}

static void readFrame(int fd, void *buffer, size_t length) {
    __block size_t received = 0;
    pumpUntil(^BOOL{
        ssize_t count = read(fd, (uint8_t *)buffer + received, length - received);
        assert(count > 0 || (count < 0 && errno == EAGAIN));
        if (count > 0) received += count;
        return received == length;
    });
}

static void checkVisibility(void) {
    NSWindow *window = [[NSWindow alloc] initWithContentRect:NSMakeRect(0,0,900,600)
        styleMask:NSWindowStyleMaskTitled backing:NSBackingStoreBuffered defer:NO];
    int input[2], output[2];
    assert(pipe(input) == 0 && pipe(output) == 0);
    assert(fcntl(input[0], F_SETFL, O_NONBLOCK) == 0);
    NSRect frame = NSMakeRect(200, 100, 700, 500);
    assert(towerTerminalAttach((__bridge void *)window, "shell", frame, input[1], output[0]));
    NSView *view = window.contentView.subviews.lastObject;
    assert(view.hidden && !view.acceptsFirstResponder && window.firstResponder != view);
    uint16_t initial[4], resized[4];
    readFrame(input[0], initial, sizeof(initial));
    assert(!initial[0] && !initial[1] && initial[2] && initial[3]);
    towerTerminalResize("shell", frame);
    pumpUntil(^BOOL{ return !view.hidden; });
    assert(window.firstResponder == view);
    assert(NSEqualRects(view.frame, NSMakeRect(200, 0, 700, 500)));
    towerTerminalHide("stale");
    assert([window makeFirstResponder:nil]);
    NSRect shorter = NSMakeRect(200, 350, 700, 250);
    towerTerminalResize("shell", shorter);
    readFrame(input[0], resized, sizeof(resized));
    assert(!view.hidden && window.firstResponder != view);
    assert(resized[2] == initial[2] && ntohs(resized[3]) < ntohs(initial[3]));
    assert(NSEqualRects(view.frame, NSMakeRect(200, 0, 700, 250)));
    assert([window makeFirstResponder:view]);
    towerTerminalHide("shell");
    pumpUntil(^BOOL{ return view.hidden; });
    assert(!view.acceptsFirstResponder && window.firstResponder != view);
    towerTerminalResize("stale", frame);
    NSEvent *key = [NSEvent keyEventWithType:NSEventTypeKeyDown location:NSZeroPoint
        modifierFlags:0 timestamp:0 windowNumber:0 context:nil characters:@"x"
        charactersIgnoringModifiers:@"x" isARepeat:NO keyCode:7];
    [view keyDown:key];
    // A terminal cursor report proves that hidden output is still processed.
    const char sample[] = "\x1b[2;3Habc\x1b[6n";
    assert(write(output[1], sample, sizeof(sample)-1) == sizeof(sample)-1);
    uint8_t response[10];
    readFrame(input[0], response, sizeof(response));
    assert(!memcmp(response, "\0\0\0\6\x1b[2;6R", sizeof(response)));
    assert(view.hidden && NSHeight(view.frame) == 250);
    towerTerminalResize("shell", shorter);
    pumpUntil(^BOOL{ return !view.hidden; });
    assert(window.firstResponder == view && view == window.contentView.subviews.lastObject);
    // Restoring the same grid must preserve the cursor from the hidden session.
    assert(write(output[1], "\x1b[6n", 4) == 4);
    readFrame(input[0], response, sizeof(response));
    assert(!memcmp(response, "\0\0\0\6\x1b[2;6R", sizeof(response)));
    [view keyDown:key];
    readFrame(input[0], response, 5);
    assert(!memcmp(response, "\0\0\0\1x", 5));
    towerTerminalHide("shell");
    towerTerminalRemove("shell");
    pumpUntil(^BOOL{ return view.superview == nil; });
    close(input[0]);
    close(output[1]);
    puts("Native hide, background output, resize, restore, stale ID and keyboard checks passed.");
}

static void expectKey(GhosttyTerminal terminal, NSString *key, unsigned short code, NSUInteger flags, const char *expected) {
    NSEvent *event = [NSEvent keyEventWithType:NSEventTypeKeyDown location:NSZeroPoint
        modifierFlags:flags timestamp:0 windowNumber:0 context:nil characters:key
        charactersIgnoringModifiers:key isARepeat:NO keyCode:code];
    NSData *bytes = towerKey(terminal, event);
    if (bytes.length != strlen(expected) || memcmp(bytes.bytes,expected,bytes.length))
        NSLog(@"Key %04x plain %@ output %@",[key characterAtIndex:0],event.charactersIgnoringModifiers, bytes);
    assert(bytes.length == strlen(expected) && !memcmp(bytes.bytes, expected, bytes.length));
}

int main(void) {
    @autoreleasepool {
        [NSApplication sharedApplication];
        checkVisibility();
        TowerScreen *screen = TowerScreen.new;
        GhosttyTerminal terminal = screen.terminal;
        assert(terminal && screen.font.pointSize == 16);
        if ([NSFont fontWithName:@"Consolas" size:16]) assert([screen.font.familyName isEqual:@"Consolas"]);
        assert(screen.cell.height == round([NSLayoutManager.new defaultLineHeightForFont:screen.font] * 1.5));
        GhosttyColorRgb palette[256];
        assert(!ghostty_terminal_get(terminal,GHOSTTY_TERMINAL_DATA_COLOR_PALETTE,palette));
        const uint32_t expected[] = {
            0x1d2021,0xd4380d,0x52c41a,0xffc069,0x4f86cd,0xd3adf7,0x597ef7,0xbfcad5,
            0x7c6f64,0xff9c6e,0xb8bb26,0xffe735,0x83a598,0xd3869b,0x8ec07c,0xffffff
        };
        for (int index=0; index<16; index++) {
            GhosttyColorRgb c=palette[index];
            assert((((uint32_t)c.r<<16) | (c.g<<8) | c.b) == expected[index]);
        }
        NSImage *image = [[NSImage alloc] initWithSize:NSMakeSize(900, 650)];
        const char *sample = "Hello \x1b[32mgreen\x1b[0m Türkçe\r\n\x1b[1;4mbold + underline\x1b[0m";
        ghostty_terminal_vt_write(terminal, (const uint8_t *)sample, strlen(sample));
        [image lockFocusFlipped:YES];
        [screen draw:NSMakeRect(0,0,900,650)];
        [image unlockFocus];
        expectKey(terminal, @"a", 0, 0, "a");
        expectKey(terminal, @"\r", 36, 0, "\r");
        expectKey(terminal, @"\t", 48, 0, "\t");
        expectKey(terminal, @"\uF700", 126, 0, "\x1b[A");
        expectKey(terminal, @"c", 8, NSEventModifierFlagControl, "\x03");
        expectKey(terminal, @"\x7f", 51, 0, "\x7f");
        assert(ghostty_paste_is_safe("pwd",3) && !ghostty_paste_is_safe("pwd\n",4));
        printf("Native render, %s 16 pt, Reformo palette, cell height, keyboard and paste checks passed.\n",
               screen.font.familyName.UTF8String);
    }
}
