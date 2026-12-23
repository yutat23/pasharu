#import <Vision/Vision.h>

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
            if (![handler performRequests:@[request] error:&error]) return error.code ?: -2;
            NSMutableArray<NSString *> *lines = [NSMutableArray array];
            for (VNRecognizedTextObservation *observation in request.results) {
                NSString *line = [observation topCandidates:1].firstObject.string;
                if (line.length) [lines addObject:line];
            }
            *out = strdup([lines componentsJoinedByString:@"\n"].UTF8String);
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
