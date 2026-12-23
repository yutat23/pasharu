#import <Vision/Vision.h>
#include <sys/sysctl.h>

// Vision に渡す画像は、編集を反映して白地に合成したグレースケール。
int32_t pasharu_ocr(const uint8_t *gray, uint32_t width, uint32_t height, int32_t language, char **out) {
    @autoreleasepool {
        CGColorSpaceRef space = CGColorSpaceCreateDeviceGray();
        CGDataProviderRef provider = CGDataProviderCreateWithData(NULL, gray, (size_t)width * height, NULL);
        CGImageRef image = CGImageCreate(width, height, 8, 8, width, space, (CGBitmapInfo)kCGImageAlphaNone,
                                         provider, NULL, false, kCGRenderingIntentDefault);
        CGColorSpaceRelease(space);
        CGDataProviderRelease(provider);
        if (!image) return -1;
        @try {
            VNRecognizeTextRequest *request = [VNRecognizeTextRequest new];
            request.recognitionLevel = VNRequestTextRecognitionLevelAccurate;
            request.recognitionLanguages = language == 2 ? @[@"en-US"] : @[@"ja-JP", @"en-US"];
            if (@available(macOS 13.0, *)) request.automaticallyDetectsLanguage = language == 0;
            VNImageRequestHandler *handler = [[VNImageRequestHandler alloc] initWithCGImage:image options:@{}];
            NSError *error = nil;
            if (![handler performRequests:@[request] error:&error]) {
#if defined(__x86_64__)
                // Apple シリコンで Intel 版を強制すると、Vision が内部エラーを返す場合がある。
                int translated = 0;
                size_t length = sizeof(translated);
                if (sysctlbyname("sysctl.proc_translated", &translated, &length, NULL, 0) == 0 && translated)
                    return -5;
#endif
                return error.code ?: -2;
            }
            NSMutableArray<NSDictionary *> *lines = [NSMutableArray array];
            for (VNRecognizedTextObservation *observation in request.results) {
                NSString *line = [observation topCandidates:1].firstObject.string;
                if (!line.length) continue;
                // Vision の左下原点を編集画面の左上原点に変換する。
                CGRect box = observation.boundingBox;
                [lines addObject:@{@"text": line, @"region": @{
                    @"x": @(CGRectGetMinX(box)), @"y": @(1.0 - CGRectGetMaxY(box)),
                    @"width": @(box.size.width), @"height": @(box.size.height)
                }}];
            }
            NSData *data = [NSJSONSerialization dataWithJSONObject:lines options:0 error:&error];
            if (!data) return error.code ?: -3;
            NSString *json = [[NSString alloc] initWithData:data encoding:NSUTF8StringEncoding];
            if (!json) return -3;
            *out = strdup(json.UTF8String);
            return *out ? 0 : -3;
        } @catch (NSException *exception) {
            return -4;
        } @finally {
            CGImageRelease(image);
        }
    }
}

void pasharu_ocr_free(char *text) {
    free(text);
}
