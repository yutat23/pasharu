#include "mf.h"
#include "reader.h"

struct VideoReader : MediaSession {
    ComPtr<IMFSourceReader> source;
    UINT32 width = 0, height = 0;
    LONG stride = 0;
    UINT32 rows = 0;

    HRESULT format() {
        ComPtr<IMFMediaType> type;
        CHECK(source->GetCurrentMediaType(MF_SOURCE_READER_FIRST_VIDEO_STREAM, &type));
        UINT32 w = 0, h = 0, pitch = 0;
        GUID subtype = {};
        CHECK(type->GetGUID(MF_MT_SUBTYPE, &subtype));
        CHECK(MFGetAttributeSize(type.Get(), MF_MT_FRAME_SIZE, &w, &h));
        if (subtype != MFVideoFormat_RGB32 || w < width || h < height || w > 4096 || h > 4096) return E_INVALIDARG;
        // デコーダは 16 画素境界まで余白を足すことがある。履歴の表示範囲と一致する場合だけ扱う。
        if (w != width || h != height) {
            MFVideoArea area = {};
            UINT32 n = 0;
            HRESULT hr = type->GetBlob(MF_MT_MINIMUM_DISPLAY_APERTURE, reinterpret_cast<UINT8 *>(&area), sizeof(area), &n);
            if (FAILED(hr)) hr = type->GetBlob(MF_MT_GEOMETRIC_APERTURE, reinterpret_cast<UINT8 *>(&area), sizeof(area), &n);
            if (FAILED(hr) || n != sizeof(area) || area.OffsetX.value || area.OffsetY.value ||
                area.OffsetX.fract || area.OffsetY.fract || UINT32(area.Area.cx) != width ||
                UINT32(area.Area.cy) != height) return E_INVALIDARG;
        }
        rows = h;
        stride = SUCCEEDED(type->GetUINT32(MF_MT_DEFAULT_STRIDE, &pitch)) ? LONG(pitch) : -LONG(w*4);
        return S_OK;
    }

    HRESULT open(const wchar_t *path, int64_t seek) {
        CHECK(initialize());
        auto createReader = reinterpret_cast<decltype(&MFCreateSourceReaderFromURL)>(
            GetProcAddress(readwrite, "MFCreateSourceReaderFromURL"));
        if (!createReader) return HRESULT_FROM_WIN32(ERROR_PROC_NOT_FOUND);
        ComPtr<IMFAttributes> attributes;
        CHECK(createAttributes(&attributes, 1));
        CHECK(attributes->SetUINT32(MF_SOURCE_READER_ENABLE_VIDEO_PROCESSING, TRUE));
        CHECK(createReader(path, attributes.Get(), &source));
        CHECK(source->SetStreamSelection(MF_SOURCE_READER_ALL_STREAMS, FALSE));
        CHECK(source->SetStreamSelection(MF_SOURCE_READER_FIRST_VIDEO_STREAM, TRUE));
        ComPtr<IMFMediaType> type;
        CHECK(createType(&type));
        CHECK(type->SetGUID(MF_MT_MAJOR_TYPE, MFMediaType_Video));
        CHECK(type->SetGUID(MF_MT_SUBTYPE, MFVideoFormat_RGB32));
        CHECK(source->SetCurrentMediaType(MF_SOURCE_READER_FIRST_VIDEO_STREAM, nullptr, type.Get()));
        CHECK(format());
        if (seek > 0) {
            PROPVARIANT position = {};
            position.vt = VT_I8;
            position.hVal.QuadPart = seek;
            const GUID time = {};
            CHECK(source->SetCurrentPosition(time, position));
        }
        return S_OK;
    }

    // 先頭行とピッチを使い、上下が逆の RGB バッファにも対応する。
    HRESULT copy(BYTE *rgba, BYTE *row, LONG pitch, BYTE *base, DWORD length) {
        const int64_t delta = int64_t(pitch) * (height - 1);
        const int64_t first = int64_t(reinterpret_cast<uintptr_t>(row)) - int64_t(reinterpret_cast<uintptr_t>(base));
        const int64_t last = first + delta;
        if (!row || !base || first < 0 || last < 0 || first + width*4 > length || last + width*4 > length) {
            return E_INVALIDARG;
        }
        for (UINT32 y = 0; y < height; ++y) {
            const BYTE *src = row + int64_t(y) * pitch;
            for (UINT32 x = 0; x < width*4; x += 4) {
                rgba[x] = src[x+2];
                rgba[x+1] = src[x+1];
                rgba[x+2] = src[x];
                rgba[x+3] = 255;
            }
            rgba += width*4;
        }
        return S_OK;
    }

    HRESULT convert(IMFSample *sample, BYTE *rgba) {
        ComPtr<IMFMediaBuffer> buffer;
        CHECK(sample->ConvertToContiguousBuffer(&buffer));
        ComPtr<IMF2DBuffer2> surface;
        BYTE *row = nullptr, *base = nullptr;
        DWORD length = 0;
        if (SUCCEEDED(buffer.As(&surface))) {
            LONG pitch = 0;
            CHECK(surface->Lock2DSize(MF2DBuffer_LockFlags_Read, &row, &pitch, &base, &length));
            HRESULT result = copy(rgba, row, pitch, base, length);
            CHECK(surface->Unlock2D());
            return result;
        }
        CHECK(buffer->Lock(&base, nullptr, &length));
        const int64_t offset = stride < 0 ? -int64_t(stride) * (rows-1) : 0;
        HRESULT result = offset < length ? copy(rgba, base + offset, stride, base, length) : E_INVALIDARG;
        CHECK(buffer->Unlock());
        return result;
    }
};

int32_t pasharu_reader_open(const uint16_t *path, uint32_t, uint32_t width, uint32_t height,
                            int64_t seek, void **out) {
    std::unique_ptr<VideoReader> video(new (std::nothrow) VideoReader());
    if (!video) return E_OUTOFMEMORY;
    video->width = width;
    video->height = height;
    CHECK(video->open(reinterpret_cast<const wchar_t *>(path), seek));
    *out = video.release();
    return S_OK;
}

int32_t pasharu_reader_next(void *handle, uint8_t *rgba, uint32_t bytes, int64_t *pts) {
    auto &video = *static_cast<VideoReader *>(handle);
    if (bytes != video.width * video.height * 4) return E_INVALIDARG;
    for (int i = 0; i < 100; ++i) {
        DWORD flags = 0;
        ComPtr<IMFSample> sample;
        CHECK(video.source->ReadSample(MF_SOURCE_READER_FIRST_VIDEO_STREAM, 0, nullptr, &flags, pts, &sample));
        if (flags & MF_SOURCE_READERF_ERROR) return E_FAIL;
        if (flags & MF_SOURCE_READERF_CURRENTMEDIATYPECHANGED) CHECK(video.format());
        if (sample) return video.convert(sample.Get(), rgba);
        if (flags & MF_SOURCE_READERF_ENDOFSTREAM) return 1;
    }
    return E_FAIL;
}

void pasharu_reader_close(void *handle) {
    delete static_cast<VideoReader *>(handle);
}
