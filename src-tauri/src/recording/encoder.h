#pragma once

#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

// 呼び出しはすべて録画スレッド上。成功は 0、時刻は 100 ナノ秒単位。
int32_t pasharu_video_open(const uint16_t *path, uint32_t length, uint32_t width,
                           uint32_t height, uint32_t fps, uint32_t bitrate, void **out);
int32_t pasharu_video_write(void *handle, const uint8_t *rgba, int64_t pts, int64_t duration);
int32_t pasharu_video_finish(void *handle, int64_t end);
void pasharu_video_close(void *handle);

#ifdef __cplusplus
}
#endif
