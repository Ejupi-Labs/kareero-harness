#ifndef KAREERO_LETTER_COUNTER_H
#define KAREERO_LETTER_COUNTER_H

#include <stddef.h>
#include <stdint.h>

#ifdef __cplusplus
#define KAREERO_LETTER_NOEXCEPT noexcept
extern "C" {
#else
#define KAREERO_LETTER_NOEXCEPT
#endif

typedef struct kareero_letter_vocabulary_v1 kareero_letter_vocabulary_v1;

enum {
    KAREERO_LETTER_COUNT_OK = 0,
    KAREERO_LETTER_COUNT_INVALID_REQUEST = 1,
    KAREERO_LETTER_COUNT_UNAVAILABLE = 2,
};

/* The caller supplies the verified original, read-only model descriptor and
 * exact effective template for the fixed v1 configuration. The descriptor must
 * remain valid until open returns. All slices are borrowed only for the call.
 * Output pointers must be writable and separate from the input storage. */
uint32_t kareero_letter_vocabulary_open_v1(
    int model_fd, const uint8_t * template_bytes, size_t template_size,
    const uint8_t * model_label, size_t model_label_size,
    kareero_letter_vocabulary_v1 ** out_vocabulary) KAREERO_LETTER_NOEXCEPT;

/* Count one complete frozen text request. On failure, out_tokens is zero.
 * Close must be exclusive with any use of the same handle. */
uint32_t kareero_letter_count_v1(
    const kareero_letter_vocabulary_v1 * vocabulary,
    const uint8_t * request, size_t request_size,
    uint32_t * out_tokens) KAREERO_LETTER_NOEXCEPT;

void kareero_letter_vocabulary_close_v1(
    kareero_letter_vocabulary_v1 * vocabulary) KAREERO_LETTER_NOEXCEPT;

#ifdef __cplusplus
}
#endif
#undef KAREERO_LETTER_NOEXCEPT

#endif
