#include <windows.h>
#include <mfapi.h>
#include <mfidl.h>
#include <mfreadwrite.h>
#include <wrl/client.h>
#include <memory>
#include "encoder.h"

using Microsoft::WRL::ComPtr;

#define CHECK(expr) do { HRESULT hr_ = (expr); if (FAILED(hr_)) return hr_; } while (0)

struct Pointer {
    HCURSOR icon = nullptr;
    int x = 0, y = 0;
};

// Media Feature Pack のない環境でも静止画を扱えるよう、録画開始時だけ読み込む。
struct VideoWriter {
    HMODULE platform = nullptr, readwrite = nullptr;
    decltype(&MFShutdown) shutdown = nullptr;
    decltype(&MFCreateMemoryBuffer) createBuffer = nullptr;
    decltype(&MFCreateSample) createSample = nullptr;
    ComPtr<IMFSinkWriter> sink;
    bool com = false;
    DWORD stream = 0, width = 0, height = 0;
    RECT area = {};
    Pointer pointer;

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

void pasharu_video_cursor_area(void *handle, int32_t x, int32_t y, uint32_t w, uint32_t h) {
    auto &video = *static_cast<VideoWriter *>(handle);
    video.area = {x, y, x + LONG(w), y + LONG(h)};
}

// DXGI の映像が届かない間も、ポインターだけ動いていればフレームを更新する。
int32_t pasharu_video_cursor_changed(void *handle, int32_t update) {
    auto &video = *static_cast<VideoWriter *>(handle);
    RECT area = video.area;
    if (IsRectEmpty(&area)) return 0;
    CURSORINFO info = {};
    info.cbSize = sizeof(info);
    Pointer next;
    if (GetCursorInfo(&info) && (info.flags & CURSOR_SHOWING) && PtInRect(&area, info.ptScreenPos)) {
        next.icon = info.hCursor;
        next.x = MulDiv(info.ptScreenPos.x - area.left, video.width, area.right - area.left);
        next.y = MulDiv(info.ptScreenPos.y - area.top, video.height, area.bottom - area.top);
    }
    const auto &last = video.pointer;
    bool changed = last.icon != next.icon || last.x != next.x || last.y != next.y;
    if (update) video.pointer = next;
    return changed;
}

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

// NV12 の色差は 2×2 画素で共有する。入力は上から下へ並んだ RGBA または BGRA。
template<bool bgra>
static void toNV12(const BYTE *pixels, BYTE *yPlane, BYTE *uvPlane, DWORD stride, DWORD width, DWORD height) {
    for (DWORD y = 0; y < height; y += 2) {
        BYTE *uv = uvPlane + (y / 2) * stride;
        for (DWORD x = 0; x < width; x += 2) {
            int r = 0, g = 0, b = 0;
            for (DWORD dy = 0; dy < 2; ++dy) {
                for (DWORD dx = 0; dx < 2; ++dx) {
                    const BYTE *p = pixels + 4 * ((y + dy) * width + x + dx);
                    const int red = p[bgra ? 2 : 0], blue = p[bgra ? 0 : 2];
                    yPlane[(y + dy) * stride + x + dx] = BYTE(16 + ((66*red + 129*p[1] + 25*blue + 128) >> 8));
                    r += red;
                    g += p[1];
                    b += blue;
                }
            }
            *uv++ = BYTE(128 + ((-38*r - 74*g + 112*b + 512) >> 10));
            *uv++ = BYTE(128 + ((112*r - 94*g - 18*b + 512) >> 10));
        }
    }
}

// 背景全体を複製せず、カーソルが重なる小さな矩形だけを DIB 上で合成する。
// 偶数境界に合わせてから NV12 の対応部分を更新し、元のフレームには書き込まない。
static void paintPointer(const VideoWriter &video, const BYTE *rgba, BYTE *yPlane, BYTE *uvPlane) {
    const auto &pointer = video.pointer;
    ICONINFO icon = {};
    if (!pointer.icon || !GetIconInfo(pointer.icon, &icon)) return;
    BITMAP bitmap = {};
    bool color = icon.hbmColor != nullptr;
    GetObjectW(color ? icon.hbmColor : icon.hbmMask, sizeof(bitmap), &bitmap);
    if (icon.hbmColor) DeleteObject(icon.hbmColor);
    if (icon.hbmMask) DeleteObject(icon.hbmMask);
    if (bitmap.bmWidth <= 0 || bitmap.bmHeight <= 0) return;
    const int screenW = video.area.right - video.area.left, screenH = video.area.bottom - video.area.top;
    const int w = MulDiv(bitmap.bmWidth, video.width, screenW);
    const int h = MulDiv(color ? bitmap.bmHeight : bitmap.bmHeight/2, video.height, screenH);
    if (w <= 0 || h <= 0 || w > 512 || h > 512) return;
    const int x = pointer.x - MulDiv(icon.xHotspot, video.width, screenW);
    const int y = pointer.y - MulDiv(icon.yHotspot, video.height, screenH);
    const int left = (x < 0 ? 0 : x) & ~1, top = (y < 0 ? 0 : y) & ~1;
    const int right = (x + w + 1) & ~1, bottom = (y + h + 1) & ~1;
    const int width = (right > int(video.width) ? int(video.width) : right) - left;
    const int height = (bottom > int(video.height) ? int(video.height) : bottom) - top;
    if (width <= 0 || height <= 0) return;
    HDC dc = CreateCompatibleDC(nullptr);
    if (!dc) return;
    BITMAPINFO info = {};
    info.bmiHeader.biSize = sizeof(BITMAPINFOHEADER);
    info.bmiHeader.biWidth = width;
    info.bmiHeader.biHeight = -height;
    info.bmiHeader.biPlanes = 1;
    info.bmiHeader.biBitCount = 32;
    void *bits = nullptr;
    HBITMAP dib = CreateDIBSection(dc, &info, DIB_RGB_COLORS, &bits, nullptr, 0);
    if (dib) {
        HGDIOBJ old = SelectObject(dc, dib);
        BYTE *bgra = static_cast<BYTE *>(bits);
        for (int row = 0; row < height; ++row) {
            const BYTE *src = rgba + 4 * ((top + row) * video.width + left);
            BYTE *dst = bgra + 4 * row * width;
            for (int i = 0; i < 4 * width; i += 4) {
                dst[i] = src[i+2];
                dst[i+1] = src[i+1];
                dst[i+2] = src[i];
                dst[i+3] = 255;
            }
        }
        if (DrawIconEx(dc, x - left, y - top, pointer.icon, w, h, 0, nullptr, DI_NORMAL)) {
            GdiFlush();
            toNV12<true>(bgra, yPlane + top * video.width + left, uvPlane + (top/2) * video.width + left,
                         video.width, width, height);
        }
        SelectObject(dc, old);
        DeleteObject(dib);
    }
    DeleteDC(dc);
}

int32_t pasharu_video_write(void *handle, const uint8_t *rgba, int64_t pts, int64_t duration) {
    auto &video = *static_cast<VideoWriter *>(handle);
    ComPtr<IMFMediaBuffer> buffer;
    DWORD length = video.width * video.height * 3 / 2;
    CHECK(video.createBuffer(length, &buffer));
    BYTE *dst = nullptr;
    CHECK(buffer->Lock(&dst, nullptr, nullptr));
    BYTE *uv = dst + video.width * video.height;
    toNV12<false>(rgba, dst, uv, video.width, video.width, video.height);
    if (video.pointer.icon) paintPointer(video, rgba, dst, uv);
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
