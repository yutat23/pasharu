#import <AppKit/AppKit.h>
@interface PSHPaintView : NSView
@end
@implementation PSHPaintView
- (void)drawRect:(NSRect)rect {
   NSRect b = self.bounds;
   [[NSColor colorWithSRGBRed:0.87 green:0.17 blue:0.07 alpha:1] setFill];
   NSRectFill(b);
   [[NSColor colorWithSRGBRed:0.08 green:0.18 blue:0.8 alpha:1] setFill];
   NSRectFill(NSMakeRect(0, 0, b.size.width, b.size.height / 2));
   [[NSColor colorWithSRGBRed:0.09 green:0.8 blue:0.3 alpha:1] setFill];
   CGFloat x = 230 + 140 * sin([NSDate timeIntervalSinceReferenceDate]*4.5);
   NSRectFill(NSMakeRect(x, 70, 24, 160));
}
@end
int main(int argc, const char *argv[]) {
 @autoreleasepool {
   NSApplication *app = [NSApplication sharedApplication];
   [app setActivationPolicy:NSApplicationActivationPolicyAccessory];
   NSRect screen = NSScreen.screens.firstObject.frame;
   NSWindow *window=[[NSWindow alloc] initWithContentRect:NSMakeRect(82,screen.size.height - 426,480,300)
     styleMask:NSWindowStyleMaskBorderless backing:NSBackingStoreBuffered defer:NO];
   BOOL moving = getenv("PASHARU_TEST_WINDOW") != NULL;
   window.title=moving ? @"Pasharu Window Fixture" : @"Pasharu Recording Fixture";
   window.opaque = YES;
   window.hasShadow = NO;
   window.level = NSFloatingWindowLevel + 2;
   window.collectionBehavior = NSWindowCollectionBehaviorCanJoinAllSpaces | NSWindowCollectionBehaviorFullScreenAuxiliary;
   PSHPaintView *pattern = [[PSHPaintView alloc] initWithFrame:NSMakeRect(0,0,480,300)];
   window.contentView = pattern;
   [window orderFrontRegardless];
   if (moving) {
     NSWindow *cover = [[NSWindow alloc] initWithContentRect:NSMakeRect(100,screen.size.height - 230,350,100)
       styleMask:NSWindowStyleMaskBorderless backing:NSBackingStoreBuffered defer:NO];
     cover.backgroundColor = NSColor.magentaColor;
     cover.level = window.level + 1;
     [cover orderFrontRegardless];
     __block int n = 0;
     [NSTimer scheduledTimerWithTimeInterval:0.15 repeats:YES block:^(NSTimer *timer){
       [window setFrameOrigin:NSMakePoint(82 + (++n * 25) % 231, screen.size.height - 426)];
       [cover orderFrontRegardless];
     }];
   }
   [NSTimer scheduledTimerWithTimeInterval:1.0/30 repeats:YES block:^(NSTimer *timer){ pattern.needsDisplay=YES; }];
   [NSTimer scheduledTimerWithTimeInterval:12 repeats:NO block:^(NSTimer *timer){ [app terminate:nil]; }];
   [app run];
 }
 return 0;
}
