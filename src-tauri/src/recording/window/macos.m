#import <ScreenCaptureKit/ScreenCaptureKit.h>
#import <CoreGraphics/CoreGraphics.h>

// 画面をまたいだ移動にも追従する。録画開始後の映像は SCStream だけから受け取る。
bool pasharu_window_bounds(uint32_t wid, uint32_t pid, int32_t *rect) {
    @autoreleasepool {
        NSArray *list = CFBridgingRelease(CGWindowListCopyWindowInfo(kCGWindowListOptionIncludingWindow, wid));
        NSDictionary *entry = list.firstObject;
        CGRect r;
        if ([entry[(id)kCGWindowOwnerPID] unsignedIntValue] != pid ||
            ![entry[(id)kCGWindowIsOnscreen] boolValue] ||
            !CGRectMakeWithDictionaryRepresentation((__bridge CFDictionaryRef)entry[(id)kCGWindowBounds], &r)) return false;
        rect[0] = r.origin.x;
        rect[1] = r.origin.y;
        rect[2] = r.size.width;
        rect[3] = r.size.height;
        return true;
    }
}

// リサイズ時の映像は左上に寄ることがある。フレームごとの有効範囲をポイントから画素に直す。
static CGRect contentPixels(NSDictionary *info, size_t width, size_t height) {
    CGRect full = CGRectMake(0, 0, width, height);
    NSDictionary *value = info[SCStreamFrameInfoContentRect];
    CGFloat scale = [info[SCStreamFrameInfoScaleFactor] doubleValue];
    CGRect rect;
    if (![value isKindOfClass:NSDictionary.class] || !(scale > 0) ||
        !CGRectMakeWithDictionaryRepresentation((__bridge CFDictionaryRef)value, &rect)) return full;
    rect = CGRectIntegral(CGRectApplyAffineTransform(rect, CGAffineTransformMakeScale(scale, scale)));
    if (CGRectIsEmpty(rect) || !CGRectContainsRect(full, rect)) return full;
    return rect;
}

static void blackPixels(uint8_t *dst, size_t count) {
    for (size_t x = 0; x < count; ++x, dst += 4) {
        dst[0] = dst[1] = dst[2] = 0;
        dst[3] = 255;
    }
}

@interface PasharuWindowCapture : NSObject <SCStreamOutput, SCStreamDelegate>
@property(nonatomic, strong) SCStream *stream;
@property(nonatomic, strong) NSCondition *condition;
@property(nonatomic, strong) id latest;
@property(nonatomic) CGRect latestRect;
@property(nonatomic) int32_t failure;
@property(atomic) BOOL closing;
@property(nonatomic) uint32_t width;
@property(nonatomic) uint32_t height;
@end

@implementation PasharuWindowCapture
- (void)stream:(SCStream *)stream didStopWithError:(NSError *)error {
    [self stopWithError:error];
}

- (void)stopWithError:(NSError *)error {
    [self.condition lock];
    self.failure = (int32_t)error.code ?: -1;
    [self.condition signal];
    [self.condition unlock];
}

- (void)stream:(SCStream *)stream didOutputSampleBuffer:(CMSampleBufferRef)sample ofType:(SCStreamOutputType)type {
    [self accept:sample];
}

- (void)accept:(CMSampleBufferRef)sample {
    @autoreleasepool {
        if (self.closing || !CMSampleBufferDataIsReady(sample)) return;
        NSArray *items = (__bridge NSArray *)CMSampleBufferGetSampleAttachmentsArray(sample, false);
        NSNumber *status = items.firstObject[SCStreamFrameInfoStatus];
        if (status && status.integerValue != SCFrameStatusComplete && status.integerValue != SCFrameStatusStarted) return;
        CVPixelBufferRef image = CMSampleBufferGetImageBuffer(sample);
        if (!image) return;
        CGRect rect = contentPixels(items.firstObject, self.width, self.height);
        [self.condition lock];
        self.latest = (__bridge id)image;
        self.latestRect = rect;
        [self.condition signal];
        [self.condition unlock];
    }
}

- (void)close {
    self.closing = YES;
    [self.stream removeStreamOutput:self type:SCStreamOutputTypeScreen error:NULL];
    [self.stream stopCaptureWithCompletionHandler:nil];
}
@end

int32_t pasharu_window_open(uint32_t wid, uint32_t pid, uint32_t width, uint32_t height,
                            uint32_t fps, bool cursor, void **out) {
    @autoreleasepool {
        __block SCWindow *target = nil;
        dispatch_semaphore_t found = dispatch_semaphore_create(0);
        [SCShareableContent getShareableContentExcludingDesktopWindows:YES onScreenWindowsOnly:YES
            completionHandler:^(SCShareableContent *content, NSError *error) {
                if (!error) for (SCWindow *window in content.windows) {
                    if (window.windowID == wid && window.owningApplication.processID == (pid_t)pid) {
                        target = window;
                        break;
                    }
                }
                dispatch_semaphore_signal(found);
            }];
        if (dispatch_semaphore_wait(found, dispatch_time(DISPATCH_TIME_NOW, 5 * NSEC_PER_SEC))) return -2;
        if (!target) return -3;
        SCContentFilter *filter = [[SCContentFilter alloc] initWithDesktopIndependentWindow:target];
        SCStreamConfiguration *config = [SCStreamConfiguration new];
        config.width = width;
        config.height = height;
        config.scalesToFit = YES;
        config.minimumFrameInterval = CMTimeMake(1, fps);
        config.pixelFormat = kCVPixelFormatType_32BGRA;
        config.showsCursor = cursor;
        config.queueDepth = 3;
        if (@available(macOS 14.0, *)) {
            config.ignoreShadowsSingleWindow = YES;
            config.preservesAspectRatio = YES;
        }
        PasharuWindowCapture *source = [PasharuWindowCapture new];
        source.width = width;
        source.height = height;
        source.condition = [NSCondition new];
        source.stream = [[SCStream alloc] initWithFilter:filter configuration:config delegate:source];
        dispatch_queue_t queue = dispatch_queue_create("pasharu.window", DISPATCH_QUEUE_SERIAL);
        NSError *error = nil;
        if (![source.stream addStreamOutput:source type:SCStreamOutputTypeScreen sampleHandlerQueue:queue error:&error])
            return (int32_t)error.code ?: -4;
        dispatch_semaphore_t started = dispatch_semaphore_create(0);
        __block int32_t result = 0;
        [source.stream startCaptureWithCompletionHandler:^(NSError *failure) {
            if (failure) result = (int32_t)failure.code ?: -4;
            if (source.closing && !failure) [source.stream stopCaptureWithCompletionHandler:nil];
            dispatch_semaphore_signal(started);
        }];
        if (dispatch_semaphore_wait(started, dispatch_time(DISPATCH_TIME_NOW, 5 * NSEC_PER_SEC))) {
            [source close];
            return -2;
        }
        if (result) {
            [source close];
            return result;
        }
        *out = (__bridge_retained void *)source;
        return 0;
    }
}

int32_t pasharu_window_next(void *handle, uint8_t *dest, size_t length) {
    @autoreleasepool {
        PasharuWindowCapture *source = (__bridge PasharuWindowCapture *)handle;
        [source.condition lock];
        if (!source.latest && !source.failure)
            [source.condition waitUntilDate:[NSDate dateWithTimeIntervalSinceNow:0.04]];
        id __attribute__((objc_precise_lifetime)) latest = source.latest;
        CGRect rect = source.latestRect;
        source.latest = nil;
        int32_t failure = source.failure;
        [source.condition unlock];
        if (failure) return failure < 0 ? failure : -1;
        if (!latest) return 0;
        CVPixelBufferRef image = (__bridge CVPixelBufferRef)latest;
        size_t w = source.width, h = source.height;
        if (CVPixelBufferGetWidth(image) != w || CVPixelBufferGetHeight(image) != h ||
            CVPixelBufferGetPixelFormatType(image) != kCVPixelFormatType_32BGRA || length != w * h * 4 ||
            CVPixelBufferLockBaseAddress(image, kCVPixelBufferLock_ReadOnly) != kCVReturnSuccess) return -5;
        const uint8_t *data = CVPixelBufferGetBaseAddress(image);
        size_t stride = CVPixelBufferGetBytesPerRow(image);
        if (data && stride >= w * 4) {
            // 黄色い輪の座標計算と同じく、縦横比を保った映像を出力の中央に置く。
            size_t width = rect.size.width, height = rect.size.height;
            size_t left = (w - width) / 2, top = (h - height) / 2;
            data += (size_t)rect.origin.y * stride + (size_t)rect.origin.x * 4;
            blackPixels(dest, top * w);
            dest += top * w * 4;
            for (size_t y = 0; y < height; ++y, dest += w * 4) {
                const uint8_t *src = data + y * stride;
                uint8_t *dst = dest + left * 4;
                blackPixels(dest, left);
                for (size_t x = 0; x < width; ++x, src += 4, dst += 4) {
                    dst[0] = src[2]; dst[1] = src[1]; dst[2] = src[0]; dst[3] = 255;
                }
                blackPixels(dst, w - left - width);
            }
            blackPixels(dest, (h - top - height) * w);
        }
        CVPixelBufferUnlockBaseAddress(image, kCVPixelBufferLock_ReadOnly);
        return data && stride >= w * 4 ? 1 : -5;
    }
}

void pasharu_window_close(void *handle) {
    @autoreleasepool {
        PasharuWindowCapture *source = (__bridge_transfer PasharuWindowCapture *)handle;
        [source close];
    }
}
