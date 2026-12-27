#import <Foundation/Foundation.h>
#import <CoreGraphics/CoreGraphics.h>

// 自動スクロールの送信先と、録画時にポインターの輪を描くウィンドウを照合する。
bool pasharu_window_at(int32_t x, int32_t y, uint32_t *wid, uint32_t *pid, int32_t *rect) {
    @autoreleasepool {
        NSArray *list = CFBridgingRelease(CGWindowListCopyWindowInfo(
            kCGWindowListOptionOnScreenOnly | kCGWindowListExcludeDesktopElements, kCGNullWindowID));
        for (NSDictionary *item in list) {
            if ([item[(id)kCGWindowAlpha] doubleValue] <= 0) continue;
            CGRect r;
            if (!CGRectMakeWithDictionaryRepresentation((__bridge CFDictionaryRef)item[(id)kCGWindowBounds], &r) ||
                !CGRectContainsPoint(r, CGPointMake(x, y))) continue;
            *wid = [item[(id)kCGWindowNumber] unsignedIntValue];
            *pid = [item[(id)kCGWindowOwnerPID] unsignedIntValue];
            rect[0] = r.origin.x;
            rect[1] = r.origin.y;
            rect[2] = r.size.width;
            rect[3] = r.size.height;
            return *wid != 0;
        }
        return false;
    }
}

int32_t pasharu_scroll_down(int32_t x, int32_t y, uint32_t pid, int32_t amount) {
    // 許可ダイアログを経て対象が変わることがあるため、許可後も自動再開しない。
    if (!CGPreflightPostEventAccess()) {
        CGRequestPostEventAccess();
        return 1;
    }
    CGEventRef event = CGEventCreateScrollWheelEvent2(NULL, kCGScrollEventUnitPixel, 1, -amount, 0, 0);
    if (!event) return -1;
    CGEventSetLocation(event, CGPointMake(x, y));
    CGEventSetFlags(event, 0);
    CGEventPostToPid((pid_t)pid, event);
    CFRelease(event);
    return 0;
}
