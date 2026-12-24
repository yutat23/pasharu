#pragma once

#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

// 呼び出しはすべて録画スレッド上。成功は 0、時刻は 100 ナノ秒単位。
int32_t pasharu_video_open(const uint16_t *path, uint32_t length, uint32_t width,
                           uint32_t height, uint32_t fps, uint32_t bitrate, int32_t audio, void **out);
int32_t pasharu_video_write(void *handle, const uint8_t *rgba, int64_t pts, int64_t duration);
// 音声は 48 kHz・左右交互の符号付き 16 ビット PCM。位置と長さは左右の組数。
int32_t pasharu_audio_write(void *handle, const int16_t *pcm, int64_t position, uint32_t frames);
int32_t pasharu_video_finish(void *handle, int64_t end);
void pasharu_video_close(void *handle);
#ifdef _WIN32
void pasharu_video_cursor_area(void *handle, int32_t x, int32_t y, uint32_t w, uint32_t h);
int32_t pasharu_video_cursor_changed(void *handle, int32_t update);
int32_t pasharu_video_cursor_point(void *handle, int32_t *x, int32_t *y);
#endif

#ifdef __cplusplus
}
#endif
