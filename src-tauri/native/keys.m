#import "screen.h"

static GhosttyKey physicalKey(unichar ch) {
    if (ch >= 'a' && ch <= 'z') return GHOSTTY_KEY_A + ch - 'a';
    if (ch >= '0' && ch <= '9') return GHOSTTY_KEY_DIGIT_0 + ch - '0';
    if (ch >= NSF1FunctionKey && ch <= NSF24FunctionKey) return GHOSTTY_KEY_F1 + ch - NSF1FunctionKey;
    switch (ch) {
        case NSUpArrowFunctionKey: return GHOSTTY_KEY_ARROW_UP;
        case NSDownArrowFunctionKey: return GHOSTTY_KEY_ARROW_DOWN;
        case NSLeftArrowFunctionKey: return GHOSTTY_KEY_ARROW_LEFT;
        case NSRightArrowFunctionKey: return GHOSTTY_KEY_ARROW_RIGHT;
        case NSHomeFunctionKey: return GHOSTTY_KEY_HOME;
        case NSEndFunctionKey: return GHOSTTY_KEY_END;
        case NSPageUpFunctionKey: return GHOSTTY_KEY_PAGE_UP;
        case NSPageDownFunctionKey: return GHOSTTY_KEY_PAGE_DOWN;
        case NSInsertFunctionKey: return GHOSTTY_KEY_INSERT;
        case NSDeleteFunctionKey: return GHOSTTY_KEY_DELETE;
        case 0x7f: return GHOSTTY_KEY_BACKSPACE;
        case 0x1b: return GHOSTTY_KEY_ESCAPE;
        case 0x19: case '\t': return GHOSTTY_KEY_TAB;
        case 3: case '\r': return GHOSTTY_KEY_ENTER;
        case ' ': return GHOSTTY_KEY_SPACE;
        default: return GHOSTTY_KEY_UNIDENTIFIED;
    }
}

NSData *towerKey(GhosttyTerminal terminal, NSEvent *event) {
    // AppKit maps the arrow keys to control bytes in charactersByApplyingModifiers:.
    // Keep its function-key code points for Ghostty's keyboard encoder.
    NSString *plain = event.charactersIgnoringModifiers.lowercaseString;
    if (!plain.length) return nil;
    unichar ch = [plain characterAtIndex:0];
    NSEventModifierFlags flags = event.modifierFlags;
    if (flags & NSEventModifierFlagCommand) return nil;
    NSData *text = [event.characters dataUsingEncoding:NSUTF8StringEncoding];
    if (ch >= 32 && ch != 127 && ch < 0xf700 && !(flags & NSEventModifierFlagControl)) return text;
    GhosttyKeyEncoder encoder = NULL;
    GhosttyKeyEvent key = NULL;
    if (ghostty_key_encoder_new(NULL, &encoder)) return nil;
    if (ghostty_key_event_new(NULL, &key)) {
        ghostty_key_encoder_free(encoder);
        return nil;
    }
    GhosttyMods mods = 0;
    if (flags & NSEventModifierFlagShift) mods |= GHOSTTY_MODS_SHIFT;
    if (flags & NSEventModifierFlagControl) mods |= GHOSTTY_MODS_CTRL;
    if (flags & NSEventModifierFlagOption) mods |= GHOSTTY_MODS_ALT;
    ghostty_key_encoder_set_from_terminal(encoder, terminal);
    ghostty_key_event_set_action(key, event.isARepeat ? GHOSTTY_KEY_ACTION_REPEAT : GHOSTTY_KEY_ACTION_PRESS);
    ghostty_key_event_set_key(key, physicalKey(ch));
    ghostty_key_event_set_mods(key, mods);
    if (ch >= 32 && ch < 127) ghostty_key_event_set_unshifted_codepoint(key, ch);
    uint8_t encoded[256];
    size_t count = 0;
    GhosttyResult result = ghostty_key_encoder_encode(encoder, key, encoded, sizeof(encoded), &count);
    ghostty_key_event_free(key);
    ghostty_key_encoder_free(encoder);
    if (!result && count) return [NSData dataWithBytes:encoded length:count];
    return ch < 0xf700 ? text : nil;
}

NSData *towerPaste(GhosttyTerminal terminal, NSWindow *window) {
    NSString *text = [NSPasteboard.generalPasteboard stringForType:NSPasteboardTypeString];
    NSData *data = [text dataUsingEncoding:NSUTF8StringEncoding];
    if (!data.length) return nil;
    if (data.length > 1024 * 1024) {
        NSBeep();
        return nil;
    }
    if (!ghostty_paste_is_safe(data.bytes, data.length)) {
        NSAlert *prompt = NSAlert.new;
        prompt.messageText = @"Paste into the remote terminal?";
        prompt.informativeText = @"This text contains line breaks or control characters. It may run commands on the server.";
        [prompt addButtonWithTitle:@"Cancel"];
        [prompt addButtonWithTitle:@"Paste"];
        if ([prompt runModal] != NSAlertSecondButtonReturn || !window.isVisible) return nil;
    }
    GhosttyTerminalModeConfig mode = {.mode = GHOSTTY_MODE_BRACKETED_PASTE};
    if (ghostty_terminal_get(terminal, GHOSTTY_TERMINAL_DATA_MODE, &mode)) return nil;
    NSMutableData *output = [NSMutableData dataWithLength:data.length + 32];
    size_t length = 0;
    if (ghostty_paste_encode((char *)data.bytes, data.length, mode.value,
                             output.mutableBytes, output.length, &length)) return nil;
    output.length = length;
    return output;
}

void towerCopy(GhosttyTerminal terminal) {
    GhosttySelection selection;
    if (ghostty_terminal_get(terminal, GHOSTTY_TERMINAL_DATA_SELECTION, &selection)) return;
    GhosttyFormatter formatter;
    if (ghostty_formatter_terminal_new(NULL, &formatter, terminal)) return;
    bool unwrap = true;
    ghostty_formatter_set(formatter, GHOSTTY_FORMATTER_OPT_UNWRAP, &unwrap);
    size_t length = 0;
    if (!ghostty_formatter_set(formatter, GHOSTTY_FORMATTER_OPT_SELECTION, &selection) &&
        ghostty_formatter_format_buf(formatter, NULL, 0, &length) == GHOSTTY_OUT_OF_SPACE &&
        length <= 4 * 1024 * 1024) {
        NSMutableData *buffer = [NSMutableData dataWithLength:length];
        if (!ghostty_formatter_format_buf(formatter, buffer.mutableBytes, length, &length)) {
            NSString *value = [[NSString alloc] initWithData:buffer encoding:NSUTF8StringEncoding];
            if (value.length) {
                [NSPasteboard.generalPasteboard clearContents];
                [NSPasteboard.generalPasteboard setString:value forType:NSPasteboardTypeString];
            }
        }
    }
    ghostty_formatter_free(formatter);
}
