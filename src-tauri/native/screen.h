#import <AppKit/AppKit.h>
#include <ghostty/vt.h>

static const CGFloat towerPadding = 10;

@interface TowerScreen : NSObject
@property (readonly) GhosttyTerminal terminal;
@property (readonly) NSSize cell;
@property (readonly) NSFont *font;
- (void)draw:(NSRect)bounds;
@end

NSData *towerKey(GhosttyTerminal terminal, NSEvent *event);
NSData *towerPaste(GhosttyTerminal terminal, NSWindow *window);
void towerCopy(GhosttyTerminal terminal);
