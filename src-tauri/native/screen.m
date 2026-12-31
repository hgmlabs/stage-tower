#import "screen.h"

static GhosttyColorRgb rgb(uint32_t value) {
    return (GhosttyColorRgb){value >> 16, value >> 8, value};
}

static NSColor *color(GhosttyColorRgb value) {
    return [NSColor colorWithSRGBRed:value.r/255.0 green:value.g/255.0 blue:value.b/255.0 alpha:1];
}

static void reformo(GhosttyTerminal terminal) {
    const uint32_t ansi[] = {
        0x1d2021, 0xd4380d, 0x52c41a, 0xffc069, 0x4F86CD, 0xd3adf7, 0x597ef7, 0xbfcad5,
        0x7c6f64, 0xff9c6e, 0xb8bb26, 0xffe735, 0x83a598, 0xd3869b, 0x8ec07c, 0xffffff
    };
    GhosttyColorRgb palette[256];
    ghostty_color_palette_default(palette);
    for (int i = 0; i < 16; i++) palette[i] = rgb(ansi[i]);
    GhosttyColorRgb foreground = rgb(0xffe735), background = rgb(0x121212), cursor = rgb(0xaeb9c4);
    ghostty_terminal_set(terminal, GHOSTTY_TERMINAL_OPT_COLOR_FOREGROUND, &foreground);
    ghostty_terminal_set(terminal, GHOSTTY_TERMINAL_OPT_COLOR_BACKGROUND, &background);
    ghostty_terminal_set(terminal, GHOSTTY_TERMINAL_OPT_COLOR_CURSOR, &cursor);
    ghostty_terminal_set(terminal, GHOSTTY_TERMINAL_OPT_COLOR_PALETTE, palette);
    const size_t lines = 10000, limit = 16 * 1024 * 1024;
    ghostty_terminal_set(terminal, GHOSTTY_TERMINAL_OPT_SCROLLBACK_MAX_LINES, &lines);
    ghostty_terminal_set(terminal, GHOSTTY_TERMINAL_OPT_SCROLLBACK_MAX_BYTES, &limit);
    // Do not expose the Mac's files, clipboard, window title or notifications to remote OSC/APC sequences.
    const uint64_t images = 0;
    ghostty_terminal_set(terminal, GHOSTTY_TERMINAL_OPT_KITTY_IMAGE_STORAGE_LIMIT, &images);
}

static NSString *grapheme(GhosttyRenderStateRowCells cells) {
    uint8_t bytes[256];
    GhosttyBuffer buffer = {.ptr = bytes, .cap = sizeof(bytes)};
    GhosttyResult status = ghostty_render_state_row_cells_get(cells,
        GHOSTTY_RENDER_STATE_ROW_CELLS_DATA_GRAPHEMES_UTF8, &buffer);
    if (status == GHOSTTY_OUT_OF_SPACE) return @"�";
    if (status != GHOSTTY_SUCCESS || !buffer.len) return nil;
    return [[NSString alloc] initWithBytes:bytes length:buffer.len encoding:NSUTF8StringEncoding];
}

@implementation TowerScreen {
    GhosttyRenderState _state;
    GhosttyRenderStateRowIterator _rows;
    GhosttyRenderStateRowCells _cells;
    GhosttyRenderStateColors _colors;
    GhosttyRenderStateCursor _cursor;
    NSArray<NSFont *> *_fonts;
    CGFloat _inset;
}

- (instancetype)init {
    if (!(self = [super init])) return nil;
    if (ghostty_terminal_new(NULL, &_terminal, 80, 24) ||
        ghostty_render_state_new(NULL, &_state) ||
        ghostty_render_state_row_iterator_new(NULL, &_rows) ||
        ghostty_render_state_row_cells_new(NULL, &_cells)) return nil;
    reformo(_terminal);
    _font = [NSFont fontWithName:@"Consolas" size:16] ?:
        [NSFont monospacedSystemFontOfSize:16 weight:NSFontWeightRegular];
    NSFontManager *manager = NSFontManager.sharedFontManager;
    _fonts = @[_font, [manager convertFont:_font toHaveTrait:NSBoldFontMask],
              [manager convertFont:_font toHaveTrait:NSItalicFontMask],
              [manager convertFont:_font toHaveTrait:NSBoldFontMask | NSItalicFontMask]];
    CGFloat height = [NSLayoutManager.new defaultLineHeightForFont:_font];
    CGFloat width = [@"M" sizeWithAttributes:@{NSFontAttributeName:_font}].width;
    _cell = NSMakeSize(ceil(width * 2) / 2, round(height * 1.5));
    _inset = floor((_cell.height - height) / 2);
    return self;
}

- (void)dealloc {
    if (_cells) ghostty_render_state_row_cells_free(_cells);
    if (_rows) ghostty_render_state_row_iterator_free(_rows);
    if (_state) ghostty_render_state_free(_state);
    if (_terminal) ghostty_terminal_free(_terminal);
}

- (void)drawCell:(NSRect)rect cursor:(BOOL)cursor {
    GhosttyColorRgb fg = _colors.foreground, bg = _colors.background;
    GhosttyStyle style = {0};
    bool selected = false;
    ghostty_render_state_row_cells_get(_cells, GHOSTTY_RENDER_STATE_ROW_CELLS_DATA_SELECTED, &selected);
    ghostty_render_state_row_cells_get(_cells, GHOSTTY_RENDER_STATE_ROW_CELLS_DATA_STYLE, &style);
    ghostty_render_state_row_cells_get(_cells, GHOSTTY_RENDER_STATE_ROW_CELLS_DATA_FG_COLOR, &fg);
    ghostty_render_state_row_cells_get(_cells, GHOSTTY_RENDER_STATE_ROW_CELLS_DATA_BG_COLOR, &bg);
    if (style.flags & GHOSTTY_STYLE_FLAG_INVERSE) {
        GhosttyColorRgb swap = fg; fg = bg; bg = swap;
    }
    if (selected) { fg = rgb(0); bg = rgb(0xaeb9c4); }
    if (cursor && _cursor.visual_style == GHOSTTY_CURSOR_STYLE_BLOCK) {
        fg = _colors.background; bg = _colors.cursor;
    }
    if (memcmp(&bg, &_colors.background, sizeof(bg))) {
        [color(bg) setFill];
        NSRectFill(rect);
    }
    if (cursor) {
        [color(_colors.cursor) set];
        if (_cursor.visual_style == GHOSTTY_CURSOR_STYLE_BAR)
            NSRectFill(NSMakeRect(rect.origin.x, rect.origin.y, 2, rect.size.height));
        if (_cursor.visual_style == GHOSTTY_CURSOR_STYLE_UNDERLINE)
            NSRectFill(NSMakeRect(rect.origin.x, NSMaxY(rect)-2, rect.size.width, 2));
        if (_cursor.visual_style == GHOSTTY_CURSOR_STYLE_BLOCK_HOLLOW) NSFrameRect(rect);
    }
    if (style.flags & GHOSTTY_STYLE_FLAG_INVISIBLE) return;
    NSString *text = grapheme(_cells);
    if (!text.length) return;
    NSColor *ink = color(fg);
    if (style.flags & GHOSTTY_STYLE_FLAG_FAINT) ink = [ink colorWithAlphaComponent:0.65];
    NSDictionary *attributes = @{
        NSFontAttributeName: _fonts[style.flags & (GHOSTTY_STYLE_FLAG_BOLD | GHOSTTY_STYLE_FLAG_ITALIC)],
        NSForegroundColorAttributeName: ink,
        NSUnderlineStyleAttributeName: @(GHOSTTY_STYLE_UNDERLINE(style) != 0),
        NSStrikethroughStyleAttributeName: @((style.flags & GHOSTTY_STYLE_FLAG_STRIKETHROUGH) != 0)
    };
    [text drawAtPoint:NSMakePoint(rect.origin.x, rect.origin.y + _inset) withAttributes:attributes];
}

- (void)draw:(NSRect)bounds {
    _colors = GHOSTTY_INIT_SIZED(GhosttyRenderStateColors);
    _cursor = GHOSTTY_INIT_SIZED(GhosttyRenderStateCursor);
    if (ghostty_render_state_update(_state, _terminal) ||
        ghostty_render_state_get(_state, GHOSTTY_RENDER_STATE_DATA_COLORS, &_colors) ||
        ghostty_render_state_get(_state, GHOSTTY_RENDER_STATE_DATA_CURSOR, &_cursor) ||
        ghostty_render_state_get(_state, GHOSTTY_RENDER_STATE_DATA_ROW_ITERATOR, &_rows)) return;
    if (!_colors.cursor_has_value) _colors.cursor = rgb(0xaeb9c4);
    [color(_colors.background) setFill];
    NSRectFill(bounds);
    uint16_t y = 0;
    while (ghostty_render_state_row_iterator_next(_rows)) {
        if (ghostty_render_state_row_get(_rows, GHOSTTY_RENDER_STATE_ROW_DATA_CELLS, &_cells)) break;
        uint16_t x = 0;
        while (ghostty_render_state_row_cells_next(_cells)) {
            NSRect rect = NSMakeRect(towerPadding + x*_cell.width, towerPadding + y*_cell.height,
                                     _cell.width, _cell.height);
            BOOL cursor = _cursor.visible && _cursor.viewport_has_value &&
                          _cursor.viewport_x == x && _cursor.viewport_y == y;
            [self drawCell:rect cursor:cursor];
            x++;
        }
        y++;
    }
    ghostty_render_state_clean(_state);
}
@end
