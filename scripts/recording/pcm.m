// 入力機器を開かずに、マイクと ScreenCaptureKit の形式を Core Media から渡す。
#import "../../src-tauri/src/recording/input.m"
#include <assert.h>

static void add(PasharuAudioInput *input, AudioStreamBasicDescription format,
                AudioBufferList *buffers, int64_t start, int count) {
    CMAudioFormatDescriptionRef description = NULL;
    assert(!CMAudioFormatDescriptionCreate(NULL, &format, 0, NULL, 0, NULL, NULL, &description));
    CMSampleBufferRef sample = NULL;
    CMSampleTimingInfo timing = { CMTimeMake(1, 48000), CMTimeMake(start, 48000), kCMTimeInvalid };
    size_t size = format.mBytesPerFrame;
    assert(!CMSampleBufferCreate(NULL, NULL, false, NULL, NULL, description, count, 1, &timing,
                                 1, &size, &sample));
    assert(!CMSampleBufferSetDataBufferFromAudioBufferList(sample, NULL, NULL, 0, buffers));
    assert(!CMSampleBufferSetDataReady(sample));
    [input accept:sample clock:CMClockGetHostTimeClock()];
    CFRelease(sample);
    CFRelease(description);
}

int main(void) {
    @autoreleasepool {
        PasharuAudioInput *input = [PasharuAudioInput new];
        input.packets = [NSMutableArray array];
        void *handle = (__bridge void *)input;
        int64_t position = -1;
        uint32_t count = 0;
        int16_t out[8] = {};
        assert(pasharu_input_next(handle, out, 4, &position, &count) == 1);

        int16_t mono[] = { INT16_MIN, 0, 1234, INT16_MAX };
        AudioStreamBasicDescription format = {
            .mSampleRate = 48000, .mFormatID = kAudioFormatLinearPCM,
            .mFormatFlags = kAudioFormatFlagIsSignedInteger | kAudioFormatFlagIsPacked,
            .mBytesPerPacket = 2, .mFramesPerPacket = 1, .mBytesPerFrame = 2,
            .mChannelsPerFrame = 1, .mBitsPerChannel = 16
        };
        AudioBufferList one = { 1, { { 1, sizeof(mono), mono } } };
        add(input, format, &one, 9600, 4);
        assert(!pasharu_input_next(handle, out, 4, &position, &count));
        assert(position == 9600 && count == 4);
        for (int i = 0; i < 4; ++i) assert(out[2*i] == mono[i] && out[2*i+1] == mono[i]);

        int16_t stereo[] = { 1, 2, 3, 4, 5, 6, 7, 8 };
        format.mChannelsPerFrame = 2;
        format.mBytesPerPacket = format.mBytesPerFrame = 4;
        one.mBuffers[0] = (AudioBuffer){ 2, sizeof(stereo), stereo };
        add(input, format, &one, 14400, 4);
        assert(!pasharu_input_next(handle, out, 4, &position, &count));
        assert(position == 14400 && count == 4 && !memcmp(out, stereo, sizeof(out)));

        float left[] = { 2.f, -2.f, 0, NAN };
        float right[] = { 0, 1.f, -1.f, INFINITY };
        format.mFormatFlags = kAudioFormatFlagIsFloat | kAudioFormatFlagIsPacked | kAudioFormatFlagIsNonInterleaved;
        format.mBitsPerChannel = 32;
        struct { AudioBufferList list; AudioBuffer extra; } two = {
            { 2, { { 1, sizeof(left), left } } }, { 1, sizeof(right), right }
        };
        add(input, format, &two.list, 19200, 4);
        assert(!pasharu_input_next(handle, out, 4, &position, &count));
        assert(position == 19200 && count == 4);
        int16_t expected[] = { 32767, 0, -32767, 32767, 0, -32767, 0, 0 };
        assert(!memcmp(out, expected, sizeof(out)));
        assert(!input.bytes && !input.packets.count);

        // キューがいっぱいになったら新しいものを優先し、容量を超えるコピーは拒否する。
        for (int i = 0; i < 130; ++i) add(input, format, &two.list, 4 * i, 4);
        assert(input.packets.count == 128 && input.bytes == 128 * sizeof(out));
        assert(!pasharu_input_next(handle, out, 4, &position, &count) && position == 8);
        assert(pasharu_input_next(handle, out, 3, &position, &count) < 0);
        [input close];
        puts("Core Media PCM OK");
    }
}
