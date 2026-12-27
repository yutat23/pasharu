#import <AppKit/AppKit.h>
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

int32_t pasharu_scroll_down(int32_t x, int32_t y, uint32_t wid, uint32_t pid, int32_t amount) {
    // 許可ダイアログを経て対象が変わることがあるため、許可後も自動再開しない。
    if (!CGPreflightPostEventAccess()) {
        CGRequestPostEventAccess();
        return 1;
    }
    @autoreleasepool {
        // CGEventPostToPid だけでは AppKit にウィンドウ番号 0 で届く。
        // NSEvent で送信先を指定し、送る前にスクロールに変換する。マウスは移動しない。
        // 別プロセスのウィンドウでは、変換後の座標がウィンドウ左上からの距離になる。
        CGFloat height = CGDisplayBounds(CGMainDisplayID()).size.height;
        NSEvent *addressed = [NSEvent mouseEventWithType:NSEventTypeMouseMoved
            location:NSMakePoint(x, height - y) modifierFlags:0 timestamp:NSProcessInfo.processInfo.systemUptime
            windowNumber:wid context:nil eventNumber:0 clickCount:0 pressure:0];
        CGEventRef base = addressed.CGEvent;
        if (!base) return -1;
        CGEventRef event = CGEventCreateCopy(base);
        if (!event) return -1;
        CGEventRef wheel = CGEventCreateScrollWheelEvent2(NULL, kCGScrollEventUnitPixel, 1, -amount, 0, 0);
        if (!wheel) {
            CFRelease(event);
            return -1;
        }
        CGEventSetType(event, kCGEventScrollWheel);
        CGEventField fields[] = {kCGScrollWheelEventDeltaAxis1, kCGScrollWheelEventPointDeltaAxis1,
                                 kCGScrollWheelEventFixedPtDeltaAxis1, kCGScrollWheelEventIsContinuous};
        for (size_t i = 0; i < sizeof(fields) / sizeof(fields[0]); ++i) {
            CGEventSetIntegerValueField(event, fields[i], CGEventGetIntegerValueField(wheel, fields[i]));
        }
        CFRelease(wheel);
        CGEventSetFlags(event, 0);
        CGEventPostToPid((pid_t)pid, event);
        CFRelease(event);
        return 0;
    }
}
