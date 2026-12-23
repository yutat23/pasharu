#pragma once
#include <windows.h>
#include <mfapi.h>
#include <mfidl.h>
#include <mfreadwrite.h>
#include <wrl/client.h>
#include <memory>

using Microsoft::WRL::ComPtr;

#define CHECK(expr) do { HRESULT hr_ = (expr); if (FAILED(hr_)) return hr_; } while (0)

// Media Feature Pack がなくても画像を扱えるよう、録画を読み書きするときだけ初期化する。
// 派生クラスの COM オブジェクトをすべて解放してから MFShutdown を呼ぶ。
struct MediaSession {
    HMODULE platform = nullptr, readwrite = nullptr;
    decltype(&MFShutdown) shutdown = nullptr;
    decltype(&MFCreateMediaType) createType = nullptr;
    decltype(&MFCreateAttributes) createAttributes = nullptr;
    bool com = false;

    ~MediaSession() {
        if (shutdown) shutdown();
        if (com) CoUninitialize();
        if (readwrite) FreeLibrary(readwrite);
        if (platform) FreeLibrary(platform);
    }

    HRESULT initialize() {
        CHECK(CoInitializeEx(nullptr, COINIT_MULTITHREADED));
        com = true;
        platform = LoadLibraryExW(L"mfplat.dll", nullptr, LOAD_LIBRARY_SEARCH_SYSTEM32);
        readwrite = LoadLibraryExW(L"mfreadwrite.dll", nullptr, LOAD_LIBRARY_SEARCH_SYSTEM32);
        if (!platform || !readwrite) return HRESULT_FROM_WIN32(ERROR_MOD_NOT_FOUND);
        auto startup = reinterpret_cast<decltype(&MFStartup)>(GetProcAddress(platform, "MFStartup"));
        auto stop = reinterpret_cast<decltype(&MFShutdown)>(GetProcAddress(platform, "MFShutdown"));
        createType = reinterpret_cast<decltype(&MFCreateMediaType)>(GetProcAddress(platform, "MFCreateMediaType"));
        createAttributes = reinterpret_cast<decltype(&MFCreateAttributes)>(GetProcAddress(platform, "MFCreateAttributes"));
        if (!startup || !stop || !createType || !createAttributes) return HRESULT_FROM_WIN32(ERROR_PROC_NOT_FOUND);
        CHECK(startup(MF_VERSION, MFSTARTUP_FULL));
        shutdown = stop;
        return S_OK;
    }
};
