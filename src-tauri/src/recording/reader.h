#pragma once
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

// OS のデコーダで 1 フレームずつ復号する。時刻は 100 ナノ秒、0 は成功、1 は終端。
int32_t pasharu_reader_open(const uint16_t *path, uint32_t length, uint32_t width,
                            uint32_t height, int64_t seek, void **out);
int32_t pasharu_reader_next(void *handle, uint8_t *rgba, uint32_t bytes, int64_t *pts);
void pasharu_reader_close(void *handle);

#ifdef __cplusplus
}
#endif
