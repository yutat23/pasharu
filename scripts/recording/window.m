// ウィンドウの内容は取得せず、ScreenCaptureKit から届くサンプルの処理を確認する。
#import "../../src-tauri/src/recording/window/macos.m"
#include <assert.h>

static void sendFrame(PasharuWindowCapture *source, SCFrameStatus status, uint8_t red) {
    // 1 行の末尾に余白が付く寸法で、原色・行順・フレームの寿命を確認する。
    CVPixelBufferRef image = NULL;
    assert(CVPixelBufferCreate(NULL, 70, 68, kCVPixelFormatType_32BGRA, NULL, &image) == kCVReturnSuccess);
    assert(CVPixelBufferLockBaseAddress(image, 0) == kCVReturnSuccess);
    for (size_t y = 0; y < 68; ++y) {
        uint8_t *row = (uint8_t *)CVPixelBufferGetBaseAddress(image) + y * CVPixelBufferGetBytesPerRow(image);
        for (size_t x = 0; x < 70; ++x) {
            row[4 * x] = x;
            row[4 * x + 1] = y;
            row[4 * x + 2] = red;
            row[4 * x + 3] = 255;
        }
    }
    CVPixelBufferUnlockBaseAddress(image, 0);
    CMVideoFormatDescriptionRef format = NULL;
    assert(CMVideoFormatDescriptionCreateForImageBuffer(NULL, image, &format) == noErr);
    CMSampleBufferRef buffer = NULL;
    CMSampleTimingInfo timing = { CMTimeMake(1, 30), kCMTimeZero, kCMTimeInvalid };
    assert(CMSampleBufferCreateReadyWithImageBuffer(NULL, image, format, &timing, &buffer) == noErr);
    NSArray *items = (__bridge NSArray *)CMSampleBufferGetSampleAttachmentsArray(buffer, true);
    NSMutableDictionary *properties = items.firstObject;
    properties[SCStreamFrameInfoStatus] = @(status);
    [source accept:buffer];
    CFRelease(buffer);
    CFRelease(format);
    CVPixelBufferRelease(image);
}

int main(void) {
    @autoreleasepool {
        PasharuWindowCapture *source = [PasharuWindowCapture new];
        source.width = 70;
        source.height = 68;
        source.condition = [NSCondition new];
        void *handle = (__bridge_retained void *)source;
        uint8_t frame[70 * 68 * 4];
        @autoreleasepool {
            sendFrame(source, SCFrameStatusStarted, 80);
            sendFrame(source, SCFrameStatusComplete, 180);
            sendFrame(source, SCFrameStatusIdle, 100);
        }
        assert(pasharu_window_next(handle, frame, sizeof(frame)) == 1);
        for (size_t y = 0; y < 68; ++y) {
            for (size_t x = 0; x < 70; ++x) {
                uint8_t *pixel = frame + 4 * (y * 70 + x);
                assert(pixel[0] == 180 && pixel[1] == y && pixel[2] == x && pixel[3] == 255);
            }
        }
        assert(pasharu_window_next(handle, frame, sizeof(frame)) == 0);
        sendFrame(source, SCFrameStatusComplete, 90);
        assert(pasharu_window_next(handle, frame, sizeof(frame) - 1) < 0);
        [source stopWithError:[NSError errorWithDomain:@"test" code:-42 userInfo:nil]];
        assert(pasharu_window_next(handle, frame, sizeof(frame)) == -42);
        pasharu_window_close(handle);
        puts("ScreenCaptureKit: latest frame, pixel layout, timeout, invalid size and interruption passed");
    }
}
