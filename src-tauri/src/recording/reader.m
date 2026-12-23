#import <AVFoundation/AVFoundation.h>
#import "reader.h"

@interface PasharuVideoReader : NSObject
@property(nonatomic, strong) AVAssetReader *reader;
@property(nonatomic, strong) AVAssetReaderTrackOutput *output;
@property(nonatomic) size_t width;
@property(nonatomic) size_t height;
@end

@implementation PasharuVideoReader
@end

static int32_t failure(NSError *error) {
    return error.code < 0 ? (int32_t)error.code : -1;
}

int32_t pasharu_reader_open(const uint16_t *path, uint32_t length, uint32_t width,
                            uint32_t height, int64_t seek, void **out) {
    @autoreleasepool {
        @try {
            NSString *name = [[NSString alloc] initWithCharacters:path length:length];
            AVURLAsset *asset = [AVURLAsset URLAssetWithURL:[NSURL fileURLWithPath:name]
                options:@{AVURLAssetPreferPreciseDurationAndTimingKey: @YES}];
            AVAssetTrack *track = [asset tracksWithMediaType:AVMediaTypeVideo].firstObject;
            if (!track || track.naturalSize.width != width || track.naturalSize.height != height) return -2;
            NSError *error = nil;
            PasharuVideoReader *video = [PasharuVideoReader new];
            video.width = width;
            video.height = height;
            video.reader = [[AVAssetReader alloc] initWithAsset:asset error:&error];
            if (!video.reader) return failure(error);
            video.output = [[AVAssetReaderTrackOutput alloc] initWithTrack:track outputSettings:@{
                (NSString *)kCVPixelBufferPixelFormatTypeKey: @(kCVPixelFormatType_32BGRA)
            }];
            video.output.alwaysCopiesSampleData = NO;
            if (![video.reader canAddOutput:video.output]) return -3;
            [video.reader addOutput:video.output];
            if (seek > 0) {
                video.reader.timeRange = CMTimeRangeMake(CMTimeMake(seek, 10000000), kCMTimePositiveInfinity);
            }
            if (![video.reader startReading]) return failure(video.reader.error);
            *out = (__bridge_retained void *)video;
            return 0;
        } @catch (NSException *exception) {
            return -4;
        }
    }
}

int32_t pasharu_reader_next(void *handle, uint8_t *rgba, uint32_t bytes, int64_t *pts) {
    @autoreleasepool {
        PasharuVideoReader *video = (__bridge PasharuVideoReader *)handle;
        CMSampleBufferRef sample = NULL;
        CVPixelBufferRef pixels = NULL;
        BOOL locked = NO;
        @try {
            sample = [video.output copyNextSampleBuffer];
            if (!sample) return video.reader.status == AVAssetReaderStatusCompleted ? 1 : failure(video.reader.error);
            CMTime time = CMSampleBufferGetPresentationTimeStamp(sample);
            if (!CMTIME_IS_NUMERIC(time)) return -5;
            *pts = CMTimeConvertScale(time, 10000000, kCMTimeRoundingMethod_Default).value;
            pixels = CMSampleBufferGetImageBuffer(sample);
            const size_t w = video.width, h = video.height;
            if (!pixels || CVPixelBufferGetPixelFormatType(pixels) != kCVPixelFormatType_32BGRA ||
                CVPixelBufferGetWidth(pixels) != w || CVPixelBufferGetHeight(pixels) != h || bytes != w*h*4) return -6;
            if (CVPixelBufferLockBaseAddress(pixels, kCVPixelBufferLock_ReadOnly) != kCVReturnSuccess) return -7;
            locked = YES;
            const uint8_t *src = CVPixelBufferGetBaseAddress(pixels);
            const size_t stride = CVPixelBufferGetBytesPerRow(pixels);
            if (!src || stride < w*4) return -8;
            for (size_t y = 0; y < h; ++y) {
                const uint8_t *row = src + y * stride;
                for (size_t x = 0; x < w*4; x += 4) {
                    rgba[x] = row[x+2];
                    rgba[x+1] = row[x+1];
                    rgba[x+2] = row[x];
                    rgba[x+3] = 255;
                }
                rgba += w*4;
            }
            return 0;
        } @catch (NSException *exception) {
            return -9;
        } @finally {
            if (locked) CVPixelBufferUnlockBaseAddress(pixels, kCVPixelBufferLock_ReadOnly);
            if (sample) CFRelease(sample);
        }
    }
}

void pasharu_reader_close(void *handle) {
    @autoreleasepool {
        PasharuVideoReader *video = (__bridge_transfer PasharuVideoReader *)handle;
        if (video.reader.status == AVAssetReaderStatusReading) [video.reader cancelReading];
    }
}
