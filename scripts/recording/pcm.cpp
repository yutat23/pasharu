// 入力機器は開かず、WASAPI と同じインターフェースから固定値を読み出す。
#include "../../src-tauri/src/recording/input.cpp"
#include <wrl/implements.h>
#include <cassert>
#include <cstdio>

using namespace Microsoft::WRL;

class Packet final : public RuntimeClass<RuntimeClassFlags<ClassicCom>, IAudioCaptureClient> {
public:
    int16_t samples[6] = { -32768, 0, 32767, 11, 12, 13 };
    HRESULT result = S_OK;
    DWORD flags = 0;
    int releases = 0;

    HRESULT STDMETHODCALLTYPE GetBuffer(BYTE **out, UINT32 *count, DWORD *status,
                                        UINT64 *, UINT64 *time) override {
        if (result != S_OK) return result;
        *out = flags & AUDCLNT_BUFFERFLAGS_SILENT ? nullptr : reinterpret_cast<BYTE *>(samples);
        *count = 3;
        *status = flags;
        *time = 12345678000000ULL;
        return S_OK;
    }
    HRESULT STDMETHODCALLTYPE ReleaseBuffer(UINT32 count) override {
        assert(count == 3);
        ++releases;
        return S_OK;
    }
    HRESULT STDMETHODCALLTYPE GetNextPacketSize(UINT32 *) override { return E_NOTIMPL; }
};

int main() {
    AudioInput input;
    auto packet = Make<Packet>();
    assert(packet);
    input.capture = packet;
    int16_t out[6] = {};
    int64_t position = -1;
    uint32_t count = 0;
    const auto read = [&] { return pasharu_input_next(&input, out, 3, &position, &count); };
    assert(read() == 0 && count == 3 && position == 12345678LL * 4800);
    assert(!memcmp(out, packet->samples, sizeof(out)));
    assert(packet->releases == 1);

    packet->flags = AUDCLNT_BUFFERFLAGS_SILENT;
    assert(read() == 0 && count == 3);
    for (auto n : out) assert(n == 0);
    packet->flags = AUDCLNT_BUFFERFLAGS_TIMESTAMP_ERROR;
    const auto before = pasharu_input_clock();
    assert(read() == 0 && position >= before - 3 && position <= pasharu_input_clock() - 3);
    assert(packet->releases == 3);

    assert(pasharu_input_next(&input, out, 2, &position, &count) == E_INVALIDARG);
    assert(packet->releases == 4);
    packet->result = AUDCLNT_S_BUFFER_EMPTY;
    assert(read() == 1);
    packet->result = AUDCLNT_E_DEVICE_INVALIDATED;
    assert(read() == AUDCLNT_E_DEVICE_INVALIDATED);
    assert(packet->releases == 4);
    puts("WASAPI PCM OK");
}
