// 実際のウィンドウや権限設定は使わず、スクロール先と送信するイベントを確認する。
#import <AppKit/AppKit.h>
#import <CoreGraphics/CoreGraphics.h>
#include <assert.h>

static bool granted;
static int requested, sent;

static bool preflight(void) { return granted; }
static bool request(void) { requested++; return true; }

// ポインターやクリックを透過する別ウィンドウの下にある実際の入力先を返す。
@interface TestWindow : NSObject
@end
@implementation TestWindow
+ (NSInteger)windowNumberAtPoint:(NSPoint)point belowWindowWithWindowNumber:(NSInteger)above {
    assert(NSThread.isMainThread && above == 0);
    CGFloat height = CGDisplayBounds(CGMainDisplayID()).size.height;
    if (NSEqualPoints(point, NSMakePoint(-679.5, height - 150.5))) return 2;
    if (NSEqualPoints(point, NSMakePoint(-399.5, height - 300.5))) return 3;
    if (point.x == -599.5) return 4;
    if (point.x == -499.5) return 5;
    if (point.x == -299.5) return 6;
    return 0;
}
@end

static NSDictionary *window(uint32_t wid, bool visible, CGRect bounds) {
    return @{
        (id)kCGWindowNumber: @(wid), (id)kCGWindowOwnerPID: @(wid + 100),
        (id)kCGWindowIsOnscreen: @(visible), (id)kCGWindowAlpha: @1,
        (id)kCGWindowBounds: CFBridgingRelease(CGRectCreateDictionaryRepresentation(bounds))
    };
}

static CFArrayRef windows(CGWindowListOption options, CGWindowID relative) {
    assert(options == kCGWindowListOptionIncludingWindow && relative != kCGNullWindowID);
    CGRect frame = CGRectMake(-800, 100, 640, 360);
    if (relative == 4) return CFBridgingRetain(@[]);
    if (relative == 2 || relative == 6) frame = CGRectMake(-700, 120, 120, 100);
    return CFBridgingRetain(@[window(relative, relative != 5, frame)]);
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

#define NSWindow TestWindow
#define CGWindowListCopyWindowInfo windows
#define CGPreflightPostEventAccess preflight
#define CGRequestPostEventAccess request
#define CGEventPostToPid post
#import "../../src-tauri/src/platform.m"

static void checkWorker(void) {
    dispatch_semaphore_t done = dispatch_semaphore_create(0);
    dispatch_queue_t worker = dispatch_get_global_queue(QOS_CLASS_USER_INITIATED, 0);
    // メインスレッドが応答しない間は送信先を推測しない。遅れて届く結果も次の照会に使わない。
    dispatch_async(worker, ^{
        assert(hitWindow(-680, 150) == kCGNullWindowID);
        dispatch_semaphore_signal(done);
    });
    assert(dispatch_semaphore_wait(done, dispatch_time(DISPATCH_TIME_NOW, 2 * NSEC_PER_SEC)) == 0);
    dispatch_async(worker, ^{
        assert(hitWindow(-400, 300) == 3);
        dispatch_semaphore_signal(done);
    });
    CFAbsoluteTime deadline = CFAbsoluteTimeGetCurrent() + 2;
    while (dispatch_semaphore_wait(done, DISPATCH_TIME_NOW) != 0) {
        assert(CFAbsoluteTimeGetCurrent() < deadline);
        CFRunLoopRunInMode(kCFRunLoopDefaultMode, 0.01, true);
    }
}

int main(void) {
    @autoreleasepool {
        checkWorker();
        uint32_t wid, pid;
        int32_t rect[4];
        assert(!pasharu_window_at(42, 200, &wid, &pid, rect));
        // クリック先の取得直後に対象が閉じた、非表示になった、移動した場合は送らない。
        assert(!pasharu_window_at(-600, 300, &wid, &pid, rect));
        assert(!pasharu_window_at(-500, 300, &wid, &pid, rect));
        assert(!pasharu_window_at(-300, 300, &wid, &pid, rect));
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
