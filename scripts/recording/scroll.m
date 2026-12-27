// 実際のウィンドウや権限設定は使わず、スクロール先と送信するイベントを確認する。
#import <AppKit/AppKit.h>
#import <CoreGraphics/CoreGraphics.h>
#include <assert.h>

static bool granted;
static int requested, sent;

static bool preflight(void) { return granted; }
static bool request(void) { requested++; return true; }

static NSDictionary *window(uint32_t wid, double alpha, CGRect bounds) {
    return @{
        (id)kCGWindowNumber: @(wid), (id)kCGWindowOwnerPID: @(wid + 100),
        (id)kCGWindowAlpha: @(alpha),
        (id)kCGWindowBounds: CFBridgingRelease(CGRectCreateDictionaryRepresentation(bounds))
    };
}

static CFArrayRef windows(CGWindowListOption options, CGWindowID relative) {
    assert(options & kCGWindowListOptionOnScreenOnly);
    assert(options & kCGWindowListExcludeDesktopElements);
    assert(relative == kCGNullWindowID);
    CGRect frame = CGRectMake(-800, 100, 640, 360);
    return CFBridgingRetain(@[
        window(1, 0, frame),
        window(2, 1, CGRectMake(-700, 120, 120, 100)),
        window(3, 1, frame)
    ]);
}

static void post(pid_t pid, CGEventRef event) {
    assert(pid == 103 && CGEventGetType(event) == kCGEventScrollWheel);
    assert([NSEvent eventWithCGEvent:event].windowNumber == 3);
    assert(CGPointEqualToPoint(CGEventGetLocation(event), CGPointMake(400, 200)));
    assert(CGEventGetFlags(event) == 0);
    assert(CGEventGetIntegerValueField(event, kCGScrollWheelEventPointDeltaAxis1) == -180);
    assert(CGEventGetIntegerValueField(event, kCGScrollWheelEventPointDeltaAxis2) == 0);
    sent++;
}

#define CGWindowListCopyWindowInfo windows
#define CGPreflightPostEventAccess preflight
#define CGRequestPostEventAccess request
#define CGEventPostToPid post
#import "../../src-tauri/src/platform.m"

int main(void) {
    @autoreleasepool {
        uint32_t wid, pid;
        int32_t rect[4];
        assert(!pasharu_window_at(42, 200, &wid, &pid, rect));
        assert(pasharu_window_at(-680, 150, &wid, &pid, rect) && wid == 2 && pid == 102);
        assert(pasharu_window_at(-400, 300, &wid, &pid, rect) && wid == 3 && pid == 103);
        assert(rect[0] == -800 && rect[1] == 100 && rect[2] == 640 && rect[3] == 360);
        int32_t x = -400 - rect[0], y = 300 - rect[1];
        assert(pasharu_scroll_down(x, y, wid, pid, 180) == 1 && sent == 0 && requested == 1);
        granted = true;
        assert(pasharu_scroll_down(x, y, wid, pid, 180) == 0 && sent == 1 && requested == 1);
        puts("CoreGraphics: hit test, permission, recipient, location, direction and scroll amount passed");
    }
}
