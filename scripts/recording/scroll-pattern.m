// 自動スクロール用。実際の NSScrollView にホイール操作が届いたときだけ動く。
#import <AppKit/AppKit.h>

@interface PSHScrollPattern : NSView
@end
@implementation PSHScrollPattern
- (BOOL)isFlipped { return YES; }
- (void)drawRect:(NSRect)rect {
    NSGraphicsContext.currentContext.shouldAntialias = NO;
    for (int y = 0; y < 661; y += 6) {
        for (int x = 0; x < 560; x += 20) {
            int c = (x * 17 + y * 59 + (x + y * 7) * (y + 11) + (y % 41) * 17) & 255;
            [(c < 128 ? NSColor.blackColor : NSColor.whiteColor) setFill];
            NSRectFill(NSMakeRect(x, y, 20, 6));
        }
    }
}
@end

int main(void) {
    @autoreleasepool {
        NSApplication *app = NSApplication.sharedApplication;
        [app setActivationPolicy:NSApplicationActivationPolicyAccessory];
        NSRect screen = NSScreen.screens.firstObject.frame;
        NSWindow *window = [[NSWindow alloc] initWithContentRect:NSMakeRect(94, NSMaxY(screen) - 485, 560, 360)
            styleMask:NSWindowStyleMaskBorderless backing:NSBackingStoreBuffered defer:NO];
        window.title = @"Pasharu Auto Scroll Fixture";
        window.opaque = YES;
        window.hasShadow = NO;
        window.level = NSStatusWindowLevel + 1;
        window.collectionBehavior = NSWindowCollectionBehaviorCanJoinAllSpaces | NSWindowCollectionBehaviorFullScreenAuxiliary;
        NSScrollView *scroll = [[NSScrollView alloc] initWithFrame:NSMakeRect(0, 0, 560, 360)];
        scroll.verticalScrollElasticity = NSScrollElasticityNone;
        scroll.horizontalScrollElasticity = NSScrollElasticityNone;
        scroll.hasVerticalScroller = NO;
        scroll.hasHorizontalScroller = NO;
        scroll.documentView = [[PSHScrollPattern alloc] initWithFrame:NSMakeRect(0, 0, 560, 661)];
        window.contentView = scroll;
        [scroll.contentView scrollToPoint:NSZeroPoint];
        [scroll reflectScrolledClipView:scroll.contentView];
        [window orderFrontRegardless];
        // 前面にあってもクリックを透過するウィンドウにはスクロールを送らない。
        NSWindow *cover = [[NSWindow alloc] initWithContentRect:window.frame
            styleMask:NSWindowStyleMaskBorderless backing:NSBackingStoreBuffered defer:NO];
        cover.opaque = NO;
        cover.backgroundColor = NSColor.clearColor;
        cover.hasShadow = NO;
        cover.ignoresMouseEvents = YES;
        [window addChildWindow:cover ordered:NSWindowAbove];
        [NSTimer scheduledTimerWithTimeInterval:30 repeats:NO block:^(NSTimer *__unused timer) { [app terminate:nil]; }];
        [app run];
    }
    return 0;
}
