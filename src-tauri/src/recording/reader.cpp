#include "mf.h"
#include "reader.h"

struct TrackReader : MediaSession {
    ComPtr<IMFSourceReader> source;

    HRESULT select(const wchar_t *path, DWORD stream, GUID kind, GUID format) {
        CHECK(initialize());
        auto createReader = reinterpret_cast<decltype(&MFCreateSourceReaderFromURL)>(
            GetProcAddress(readwrite, "MFCreateSourceReaderFromURL"));
        if (!createReader) return HRESULT_FROM_WIN32(ERROR_PROC_NOT_FOUND);
        ComPtr<IMFAttributes> attributes;
        if (kind == MFMediaType_Video) {
            CHECK(createAttributes(&attributes, 1));
            CHECK(attributes->SetUINT32(MF_SOURCE_READER_ENABLE_VIDEO_PROCESSING, TRUE));
        }
        CHECK(createReader(path, attributes.Get(), &source));
        CHECK(source->SetStreamSelection(MF_SOURCE_READER_ALL_STREAMS, FALSE));
        CHECK(source->SetStreamSelection(stream, TRUE));
        ComPtr<IMFMediaType> type;
        CHECK(createType(&type));
        CHECK(type->SetGUID(MF_MT_MAJOR_TYPE, kind));
        CHECK(type->SetGUID(MF_MT_SUBTYPE, format));
        return source->SetCurrentMediaType(stream, nullptr, type.Get());
    }

    HRESULT seekTo(int64_t seek) {
        if (seek <= 0) return S_OK;
        PROPVARIANT position = {};
        position.vt = VT_I8;
        position.hVal.QuadPart = seek;
        const GUID time = {};
        return source->SetCurrentPosition(time, position);
    }
};

struct VideoReader : TrackReader {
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
        CHECK(select(path, MF_SOURCE_READER_FIRST_VIDEO_STREAM, MFMediaType_Video, MFVideoFormat_RGB32));
        CHECK(format());
        return seekTo(seek);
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

struct AudioReader : TrackReader {
    HRESULT format() {
        ComPtr<IMFMediaType> type;
        CHECK(source->GetCurrentMediaType(MF_SOURCE_READER_FIRST_AUDIO_STREAM, &type));
        GUID subtype = {};
        UINT32 rate = 0, channels = 0, bits = 0, align = 0;
        CHECK(type->GetGUID(MF_MT_SUBTYPE, &subtype));
        CHECK(type->GetUINT32(MF_MT_AUDIO_SAMPLES_PER_SECOND, &rate));
        CHECK(type->GetUINT32(MF_MT_AUDIO_NUM_CHANNELS, &channels));
        CHECK(type->GetUINT32(MF_MT_AUDIO_BITS_PER_SAMPLE, &bits));
        CHECK(type->GetUINT32(MF_MT_AUDIO_BLOCK_ALIGNMENT, &align));
        if (subtype != MFAudioFormat_PCM || rate != 48000 || channels != 2 || bits != 16 || align != 4)
            return E_INVALIDARG;
        return S_OK;
    }
};

int32_t pasharu_pcm_open(const uint16_t *path, uint32_t, int64_t seek, void **out) {
    std::unique_ptr<AudioReader> audio(new (std::nothrow) AudioReader());
    if (!audio) return E_OUTOFMEMORY;
    CHECK(audio->select(reinterpret_cast<const wchar_t *>(path), MF_SOURCE_READER_FIRST_AUDIO_STREAM,
                        MFMediaType_Audio, MFAudioFormat_PCM));
    CHECK(audio->format());
    CHECK(audio->seekTo(seek * 10000000 / 48000));
    *out = audio.release();
    return S_OK;
}

int32_t pasharu_pcm_next(void *handle, int16_t *pcm, uint32_t capacity, int64_t *position, uint32_t *frames) {
    auto &audio = *static_cast<AudioReader *>(handle);
    for (int i = 0; i < 100; ++i) {
        DWORD flags = 0;
        LONGLONG pts = 0;
        ComPtr<IMFSample> sample;
        CHECK(audio.source->ReadSample(MF_SOURCE_READER_FIRST_AUDIO_STREAM, 0, nullptr, &flags, &pts, &sample));
        if (flags & MF_SOURCE_READERF_ERROR) return E_FAIL;
        if (flags & MF_SOURCE_READERF_CURRENTMEDIATYPECHANGED) CHECK(audio.format());
        if (sample) {
            ComPtr<IMFMediaBuffer> buffer;
            CHECK(sample->ConvertToContiguousBuffer(&buffer));
            BYTE *data = nullptr;
            DWORD length = 0;
            CHECK(buffer->Lock(&data, nullptr, &length));
            bool valid = data && length && length % 4 == 0 && length / 4 <= capacity;
            if (valid) memcpy(pcm, data, length);
            CHECK(buffer->Unlock());
            if (!valid) return E_INVALIDARG;
            *frames = length / 4;
            *position = pts / 10000000 * 48000 + (pts % 10000000 * 48000 + (pts >= 0 ? 5000000 : -5000000)) / 10000000;
            return S_OK;
        }
        if (flags & MF_SOURCE_READERF_ENDOFSTREAM) return 1;
    }
    return E_FAIL;
}

void pasharu_pcm_close(void *handle) {
    delete static_cast<AudioReader *>(handle);
}
