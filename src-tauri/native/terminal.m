#import "screen.h"
#include <arpa/inet.h>
#include <errno.h>
#include <fcntl.h>
#include <unistd.h>

@interface TowerTerminal : NSView
@property (copy) NSString *token;
- (BOOL)startInput:(int)input output:(int)output;
- (void)stop;
- (void)write:(NSData *)data;
- (void)resizeGrid;
@end

static void reply(GhosttyTerminal terminal, void *context, const uint8_t *bytes, size_t length) {
    (void)terminal;
    TowerTerminal *view = (__bridge TowerTerminal *)context;
    [view write:[NSData dataWithBytes:bytes length:length]];
}

@implementation TowerTerminal {
    TowerScreen *_screen;
    dispatch_source_t _reader;
    NSMutableData *_pending;
    int _input;
    BOOL _ended, _waiting;
    uint16_t _columns, _rows;
    GhosttyPoint _anchor;
    CGFloat _scroll;
}

- (BOOL)isFlipped { return YES; }
- (BOOL)acceptsFirstResponder { return !self.hidden; }
- (BOOL)acceptsFirstMouse:(NSEvent *)event { return YES; }
- (BOOL)isOpaque { return YES; }

- (BOOL)startInput:(int)input output:(int)output {
    _screen = TowerScreen.new;
    if (!_screen || fcntl(input, F_SETFL, O_NONBLOCK) < 0 || fcntl(output, F_SETFL, O_NONBLOCK) < 0)
        return NO;
    fcntl(input, F_SETNOSIGPIPE, 1);
    _reader = dispatch_source_create(DISPATCH_SOURCE_TYPE_READ, output, 0, dispatch_get_main_queue());
    if (!_reader) return NO;
    self.appearance = [NSAppearance appearanceNamed:NSAppearanceNameDarkAqua];
    self.accessibilityElement = YES;
    self.accessibilityRole = NSAccessibilityGroupRole;
    self.accessibilityLabel = @"Remote terminal";
    _pending = NSMutableData.data;
    _input = input;
    ghostty_terminal_set(_screen.terminal, GHOSTTY_TERMINAL_OPT_USERDATA, (__bridge void *)self);
    ghostty_terminal_set(_screen.terminal, GHOSTTY_TERMINAL_OPT_WRITE_PTY, reply);
    __weak TowerTerminal *weak = self;
    dispatch_source_set_event_handler(_reader, ^{ [weak readFrom:output]; });
    dispatch_source_set_cancel_handler(_reader, ^{ close(output); });
    dispatch_resume(_reader);
    [self resizeGrid];
    return YES;
}

- (void)stop {
    if (_ended) return;
    _ended = YES;
    dispatch_source_cancel(_reader);
    close(_input);
    _pending.length = 0;
    self.needsDisplay = YES;
}

- (void)readFrom:(int)output {
    if (_ended) return;
    uint8_t bytes[32768];
    for (int batch = 0; batch < 4; batch++) {
        ssize_t count = read(output, bytes, sizeof(bytes));
        if (count < 0 && (errno == EINTR || errno == EAGAIN)) break;
        if (count <= 0) return [self stop];
        ghostty_terminal_vt_write(_screen.terminal, bytes, count);
    }
    self.needsDisplay = YES;
}

- (void)flush {
    if (_waiting || _ended) return;
    while (_pending.length) {
        ssize_t written = write(_input, _pending.bytes, _pending.length);
        if (written > 0) {
            [_pending replaceBytesInRange:NSMakeRange(0, written) withBytes:NULL length:0];
            continue;
        }
        if (written < 0 && errno == EINTR) continue;
        if (written < 0 && errno == EAGAIN) {
            _waiting = YES;
            dispatch_after(dispatch_time(DISPATCH_TIME_NOW, 10 * NSEC_PER_MSEC), dispatch_get_main_queue(), ^{
                self->_waiting = NO;
                [self flush];
            });
            return;
        }
        [self stop];
        return;
    }
}

- (void)write:(NSData *)data {
    if (_ended || !data.length) return;
    if (data.length + _pending.length > 2 * 1024 * 1024) return [self stop];
    for (NSUInteger offset = 0; offset < data.length;) {
        uint32_t count = MIN(65536, data.length - offset);
        uint32_t size = htonl(count);
        [_pending appendBytes:&size length:sizeof(size)];
        [_pending appendBytes:(const uint8_t *)data.bytes + offset length:count];
        offset += count;
    }
    [self flush];
}

- (void)resizeGrid {
    if (_ended) return;
    NSSize size = _screen.cell;
    uint16_t columns = MIN(1024, MAX(1, (NSWidth(self.bounds) - 2*towerPadding)/size.width));
    uint16_t rows = MIN(512, MAX(1, (NSHeight(self.bounds) - 2*towerPadding)/size.height));
    if (columns == _columns && rows == _rows) return;
    if (ghostty_terminal_resize(_screen.terminal, columns, rows, round(size.width), size.height))
        return [self stop];
    _columns = columns;
    _rows = rows;
    uint16_t frame[] = {0, 0, htons(columns), htons(rows)};
    [_pending appendBytes:frame length:sizeof(frame)];
    [self flush];
    self.needsDisplay = YES;
}

- (void)drawRect:(NSRect)dirty {
    [_screen draw:self.bounds];
    if (!_ended) return;
    NSRect footer = NSMakeRect(0, NSHeight(self.bounds) - 42, NSWidth(self.bounds), 42);
    [NSColor.blackColor setFill];
    NSRectFill(footer);
    [@"Remote shell ended. Close the terminal to return."
        drawAtPoint:NSMakePoint(towerPadding, NSMinY(footer) + 10)
        withAttributes:@{NSFontAttributeName:_screen.font, NSForegroundColorAttributeName:NSColor.whiteColor}];
}

- (void)send:(NSData *)bytes {
    if (self.hidden || _ended || !bytes.length) return;
    ghostty_terminal_set(_screen.terminal, GHOSTTY_TERMINAL_OPT_SELECTION, NULL);
    ghostty_terminal_scroll_viewport(_screen.terminal,
        (GhosttyTerminalScrollViewport){.tag = GHOSTTY_TERMINAL_SCROLL_VIEWPORT_BOTTOM});
    self.needsDisplay = YES;
    [self write:bytes];
}

- (void)keyDown:(NSEvent *)event { [self send:towerKey(_screen.terminal, event)]; }
- (void)copy:(id)sender { if (!self.hidden) towerCopy(_screen.terminal); }
- (void)paste:(id)sender { if (!self.hidden && !_ended) [self send:towerPaste(_screen.terminal, self.window)]; }

- (BOOL)performKeyEquivalent:(NSEvent *)event {
    if (self.window.firstResponder == self && (event.modifierFlags & NSEventModifierFlagCommand)) {
        NSString *letter = event.charactersIgnoringModifiers.lowercaseString;
        if ([letter isEqual:@"c"]) { [self copy:self]; return YES; }
        if ([letter isEqual:@"v"]) { [self paste:self]; return YES; }
    }
    return [super performKeyEquivalent:event];
}

- (GhosttyPoint)cellForEvent:(NSEvent *)event {
    NSPoint p = [self convertPoint:event.locationInWindow fromView:nil];
    CGFloat column = floor((p.x - towerPadding) / _screen.cell.width);
    CGFloat row = floor((p.y - towerPadding) / _screen.cell.height);
    return (GhosttyPoint){.tag = GHOSTTY_POINT_TAG_VIEWPORT, .value.coordinate = {
        .x = MIN(_columns - 1, MAX(0, column)), .y = MIN(_rows - 1, MAX(0, row))}};
}

- (void)mouseDown:(NSEvent *)event {
    [self.window makeFirstResponder:self];
    _anchor = [self cellForEvent:event];
    ghostty_terminal_set(_screen.terminal, GHOSTTY_TERMINAL_OPT_SELECTION, NULL);
    self.needsDisplay = YES;
}

- (void)mouseDragged:(NSEvent *)event {
    GhosttySelection selected = {0};
    GhosttyTerminal terminal = _screen.terminal;
    if (ghostty_terminal_grid_ref(terminal, _anchor, &selected.start) ||
        ghostty_terminal_grid_ref(terminal, [self cellForEvent:event], &selected.end)) return;
    ghostty_terminal_set(terminal, GHOSTTY_TERMINAL_OPT_SELECTION, &selected);
    self.needsDisplay = YES;
}

- (void)scrollWheel:(NSEvent *)event {
    _scroll += event.scrollingDeltaY / (event.hasPreciseScrollingDeltas ? _screen.cell.height / 2 : 1);
    NSInteger lines = trunc(_scroll);
    _scroll -= lines;
    if (!lines) return;
    ghostty_terminal_scroll_viewport(_screen.terminal,
        (GhosttyTerminalScrollViewport){.tag = GHOSTTY_TERMINAL_SCROLL_VIEWPORT_DELTA, .value.delta = -lines});
    self.needsDisplay = YES;
}
@end

// This app has one workspace. All view ownership and libghostty calls stay on the main thread.
static TowerTerminal *active;

static NSRect frameIn(NSView *host, NSRect frame) {
    // The web workspace ends at the bottom right. AppKit may include a
    // title bar in the content view, including during full-screen transitions.
    // Use the actual remaining height below the web header, never its top offset.
    frame.size.height = floor(frame.size.height);
    frame.origin.y = host.isFlipped ? NSMaxY(host.bounds) - NSHeight(frame) : NSMinY(host.bounds);
    return NSIntersectionRect(frame, host.bounds);
}

bool towerTerminalAttach(void *handle, const char *token, NSRect frame, int input, int output) {
    NSWindow *window = (__bridge NSWindow *)handle;
    NSView *host = window.contentView;
    NSRect rect = frameIn(host, frame);
    TowerTerminal *view = [[TowerTerminal alloc] initWithFrame:rect];
    if (active || !host || NSIsEmptyRect(rect) || ![view startInput:input output:output]) {
        close(input);
        close(output);
        return false;
    }
    active = view;
    active.token = [NSString stringWithUTF8String:token];
    // Opening SSH is asynchronous. Wait for current workspace bounds before showing.
    view.hidden = YES;
    [host addSubview:view positioned:NSWindowAbove relativeTo:nil];
    return true;
}

void towerTerminalResize(const char *token, NSRect frame) {
    NSString *key = [NSString stringWithUTF8String:token];
    dispatch_async(dispatch_get_main_queue(), ^{
        if (![active.token isEqual:key]) return;
        NSRect rect = frameIn(active.superview, frame);
        if (NSIsEmptyRect(rect)) return;
        active.frame = rect;
        [active resizeGrid];
        if (active.hidden) {
            active.hidden = NO;
            active.needsDisplay = YES;
            [active.window makeFirstResponder:active];
        }
    });
}

void towerTerminalHide(const char *token) {
    NSString *key = [NSString stringWithUTF8String:token];
    dispatch_async(dispatch_get_main_queue(), ^{
        if (![active.token isEqual:key]) return;
        if (active.window.firstResponder == active) [active.window makeFirstResponder:nil];
        // Keep the reader, Ghostty screen and remote PTY alive at the last grid size.
        active.hidden = YES;
    });
}

void towerTerminalRemove(const char *token) {
    NSString *key = [NSString stringWithUTF8String:token];
    dispatch_async(dispatch_get_main_queue(), ^{
        if (![active.token isEqual:key]) return;
        [active stop];
        [active removeFromSuperview];
        active = nil;
    });
}
