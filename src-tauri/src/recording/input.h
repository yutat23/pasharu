#pragma once
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

// 音声を選択した区間だけ開き、停止と一時停止のたびに閉じる。
// マイク = 1、PC の音 = 2。時刻は単調時計を 48 kHz のサンプル数に換算した値。
int64_t pasharu_input_clock(void);
int32_t pasharu_input_open(int32_t source, uint32_t display, void **out);
// 0 は成功、1 はデータ待ち。他はエラー。容量と長さは 16 ビット左右の組数。
int32_t pasharu_input_next(void *handle, int16_t *pcm, uint32_t capacity,
                           int64_t *position, uint32_t *frames);
void pasharu_input_close(void *handle);

#ifdef __APPLE__
// request = 1 のときだけ初回の許可画面を出す。0 は許可済み、1 は応答待ち。
int32_t pasharu_mic_permission(int32_t request);
#endif

#ifdef __cplusplus
}
#endif
