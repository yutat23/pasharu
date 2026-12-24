#include <windows.h>
#include <audioclient.h>
#include <mmdeviceapi.h>
#include <wrl/client.h>
#include <memory>
#include "input.h"

using Microsoft::WRL::ComPtr;

#define CHECK(expr) do { HRESULT hr_ = (expr); if (FAILED(hr_)) return hr_; } while (0)

int64_t pasharu_input_clock(void) {
    LARGE_INTEGER value, freq;
    QueryPerformanceFrequency(&freq);
    QueryPerformanceCounter(&value);
    return value.QuadPart / freq.QuadPart * 48000 +
        value.QuadPart % freq.QuadPart * 48000 / freq.QuadPart;
}

struct AudioInput {
    ComPtr<IAudioClient> client;
    ComPtr<IAudioCaptureClient> capture;
    bool com = false, running = false;

    ~AudioInput() {
        if (running) client->Stop();
        capture.Reset();
        client.Reset();
        if (com) CoUninitialize();
    }

    HRESULT open(bool loopback) {
        CHECK(CoInitializeEx(nullptr, COINIT_MULTITHREADED));
        com = true;
        ComPtr<IMMDeviceEnumerator> devices;
        CHECK(CoCreateInstance(__uuidof(MMDeviceEnumerator), nullptr, CLSCTX_INPROC_SERVER,
                               IID_PPV_ARGS(&devices)));
        ComPtr<IMMDevice> device;
        CHECK(devices->GetDefaultAudioEndpoint(loopback ? eRender : eCapture, eConsole, &device));
        CHECK(device->Activate(__uuidof(IAudioClient), CLSCTX_ALL, nullptr,
                               reinterpret_cast<void **>(client.GetAddressOf())));
        // 既定デバイスのサンプリング周波数やチャンネル数に合わせる処理は共有モードの OS に任せる。
        WAVEFORMATEX format = {};
        format.wFormatTag = WAVE_FORMAT_PCM;
        format.nChannels = 2;
        format.nSamplesPerSec = 48000;
        format.wBitsPerSample = 16;
        format.nBlockAlign = 4;
        format.nAvgBytesPerSec = 48000 * 4;
        DWORD flags = AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM | AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY;
        if (loopback) flags |= AUDCLNT_STREAMFLAGS_LOOPBACK;
        CHECK(client->Initialize(AUDCLNT_SHAREMODE_SHARED, flags, 10000000, 0, &format, nullptr));
        CHECK(client->GetService(IID_PPV_ARGS(&capture)));
        CHECK(client->Start());
        running = true;
        return S_OK;
    }
};

int32_t pasharu_input_open(int32_t source, uint32_t, void **out) {
    if (source != 1 && source != 2) return E_INVALIDARG;
    std::unique_ptr<AudioInput> input(new (std::nothrow) AudioInput());
    if (!input) return E_OUTOFMEMORY;
    CHECK(input->open(source == 2));
    *out = input.release();
    return 0;
}

int32_t pasharu_input_next(void *handle, int16_t *pcm, uint32_t capacity,
                           int64_t *position, uint32_t *frames) {
    auto &input = *static_cast<AudioInput *>(handle);
    BYTE *data = nullptr;
    DWORD flags = 0;
    UINT32 count = 0;
    UINT64 qpc = 0;
    HRESULT hr = input.capture->GetBuffer(&data, &count, &flags, nullptr, &qpc);
    if (hr == AUDCLNT_S_BUFFER_EMPTY) return 1;
    if (FAILED(hr)) return hr;
    const bool silent = (flags & AUDCLNT_BUFFERFLAGS_SILENT) != 0;
    const bool valid = count && count <= capacity && (silent || data);
    if (valid) {
        if (silent) memset(pcm, 0, count * 4);
        else memcpy(pcm, data, count * 4);
    }
    CHECK(input.capture->ReleaseBuffer(count));
    if (!valid) return E_INVALIDARG;
    // GetBuffer は先頭フレームの QPC 時刻を 100 ns 単位で返す。
    *position = (flags & AUDCLNT_BUFFERFLAGS_TIMESTAMP_ERROR) || !qpc
        ? pasharu_input_clock() - count
        : int64_t(qpc / 10000000 * 48000 + qpc % 10000000 * 48000 / 10000000);
    *frames = count;
    return 0;
}

void pasharu_input_close(void *handle) {
    delete static_cast<AudioInput *>(handle);
}
