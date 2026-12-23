#include <windows.h>
#include <mfapi.h>
#include <mfidl.h>
#include <mfreadwrite.h>
#include <wrl/client.h>
#include <memory>
#include "encoder.h"

using Microsoft::WRL::ComPtr;

#define CHECK(expr) do { HRESULT hr_ = (expr); if (FAILED(hr_)) return hr_; } while (0)

// Media Feature Pack のない環境でも静止画を扱えるよう、録画開始時だけ読み込む。
struct VideoWriter {
    HMODULE platform = nullptr, readwrite = nullptr;
    decltype(&MFShutdown) shutdown = nullptr;
    decltype(&MFCreateMemoryBuffer) createBuffer = nullptr;
    decltype(&MFCreateSample) createSample = nullptr;
    ComPtr<IMFSinkWriter> sink;
    bool com = false;
    DWORD stream = 0, width = 0, height = 0;

    ~VideoWriter() {
        sink.Reset();
        if (shutdown) shutdown();
        if (com) CoUninitialize();
        if (readwrite) FreeLibrary(readwrite);
        if (platform) FreeLibrary(platform);
    }

    HRESULT open(const wchar_t *path, DWORD fps, DWORD bitrate) {
        CHECK(CoInitializeEx(nullptr, COINIT_MULTITHREADED));
        com = true;
        platform = LoadLibraryExW(L"mfplat.dll", nullptr, LOAD_LIBRARY_SEARCH_SYSTEM32);
        readwrite = LoadLibraryExW(L"mfreadwrite.dll", nullptr, LOAD_LIBRARY_SEARCH_SYSTEM32);
        if (!platform || !readwrite) return HRESULT_FROM_WIN32(ERROR_MOD_NOT_FOUND);
        auto startup = reinterpret_cast<decltype(&MFStartup)>(GetProcAddress(platform, "MFStartup"));
        auto stop = reinterpret_cast<decltype(&MFShutdown)>(GetProcAddress(platform, "MFShutdown"));
        auto createType = reinterpret_cast<decltype(&MFCreateMediaType)>(GetProcAddress(platform, "MFCreateMediaType"));
        createBuffer = reinterpret_cast<decltype(createBuffer)>(GetProcAddress(platform, "MFCreateMemoryBuffer"));
        createSample = reinterpret_cast<decltype(createSample)>(GetProcAddress(platform, "MFCreateSample"));
        auto createSink = reinterpret_cast<decltype(&MFCreateSinkWriterFromURL)>(
            GetProcAddress(readwrite, "MFCreateSinkWriterFromURL"));
        if (!startup || !stop || !createType || !createBuffer || !createSample || !createSink) {
            return HRESULT_FROM_WIN32(ERROR_PROC_NOT_FOUND);
        }
        CHECK(startup(MF_VERSION, MFSTARTUP_FULL));
        shutdown = stop;
        CHECK(createSink(path, nullptr, nullptr, &sink));
        for (bool output : {true, false}) {
            ComPtr<IMFMediaType> type;
            CHECK(createType(&type));
            CHECK(type->SetGUID(MF_MT_MAJOR_TYPE, MFMediaType_Video));
            CHECK(type->SetGUID(MF_MT_SUBTYPE, output ? MFVideoFormat_H264 : MFVideoFormat_NV12));
            CHECK(type->SetUINT32(MF_MT_INTERLACE_MODE, MFVideoInterlace_Progressive));
            CHECK(MFSetAttributeSize(type.Get(), MF_MT_FRAME_SIZE, width, height));
            CHECK(MFSetAttributeRatio(type.Get(), MF_MT_FRAME_RATE, fps, 1));
            CHECK(MFSetAttributeRatio(type.Get(), MF_MT_PIXEL_ASPECT_RATIO, 1, 1));
            if (output) {
                CHECK(type->SetUINT32(MF_MT_AVG_BITRATE, bitrate));
                CHECK(sink->AddStream(type.Get(), &stream));
            } else {
                CHECK(type->SetUINT32(MF_MT_DEFAULT_STRIDE, width));
                CHECK(sink->SetInputMediaType(stream, type.Get(), nullptr));
            }
        }
        return sink->BeginWriting();
    }
};

int32_t pasharu_video_open(const uint16_t *path, uint32_t, uint32_t width,
                           uint32_t height, uint32_t fps, uint32_t bitrate, void **out) {
    std::unique_ptr<VideoWriter> video(new (std::nothrow) VideoWriter());
    if (!video) return E_OUTOFMEMORY;
    video->width = width;
    video->height = height;
    CHECK(video->open(reinterpret_cast<const wchar_t *>(path), fps, bitrate));
    *out = video.release();
    return S_OK;
}

// NV12 の色差は 2×2 画素で共有する。入力は上から下へ並んだ RGBA。
static void toNV12(const BYTE *rgba, BYTE *yPlane, DWORD width, DWORD height) {
    BYTE *uv = yPlane + width * height;
    for (DWORD y = 0; y < height; y += 2) {
        for (DWORD x = 0; x < width; x += 2) {
            int r = 0, g = 0, b = 0;
            for (DWORD dy = 0; dy < 2; ++dy) {
                DWORD offset = (y + dy) * width + x;
                for (DWORD dx = 0; dx < 2; ++dx) {
                    const BYTE *p = rgba + 4 * (offset + dx);
                    yPlane[offset + dx] = BYTE(16 + ((66*p[0] + 129*p[1] + 25*p[2] + 128) >> 8));
                    r += p[0];
                    g += p[1];
                    b += p[2];
                }
            }
            *uv++ = BYTE(128 + ((-38*r - 74*g + 112*b + 512) >> 10));
            *uv++ = BYTE(128 + ((112*r - 94*g - 18*b + 512) >> 10));
        }
    }
}

int32_t pasharu_video_write(void *handle, const uint8_t *rgba, int64_t pts, int64_t duration) {
    auto &video = *static_cast<VideoWriter *>(handle);
    ComPtr<IMFMediaBuffer> buffer;
    DWORD length = video.width * video.height * 3 / 2;
    CHECK(video.createBuffer(length, &buffer));
    BYTE *dst = nullptr;
    CHECK(buffer->Lock(&dst, nullptr, nullptr));
    toNV12(rgba, dst, video.width, video.height);
    CHECK(buffer->Unlock());
    CHECK(buffer->SetCurrentLength(length));
    ComPtr<IMFSample> sample;
    CHECK(video.createSample(&sample));
    CHECK(sample->AddBuffer(buffer.Get()));
    CHECK(sample->SetSampleTime(pts));
    CHECK(sample->SetSampleDuration(duration));
    return video.sink->WriteSample(video.stream, sample.Get());
}

int32_t pasharu_video_finish(void *handle, int64_t) {
    return static_cast<VideoWriter *>(handle)->sink->Finalize();
}

void pasharu_video_close(void *handle) {
    delete static_cast<VideoWriter *>(handle);
}
