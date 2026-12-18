#ifndef ROC_LANG_H
#define ROC_LANG_H

#include <stddef.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

#define ROC_LANG_ABI_VERSION 1u

typedef enum roc_lang_status {
    ROC_LANG_OK = 0,
    ROC_LANG_COMPILE_ERRORS = 1,
    ROC_LANG_NOT_PREPARED = 2,
    ROC_LANG_ENTRYPOINT_NOT_FOUND = 3,
    ROC_LANG_CRASH = 4,
    ROC_LANG_RUNTIME_ERROR = 5,
    ROC_LANG_OUT_OF_MEMORY = 6,
    ROC_LANG_INVALID_ARGUMENT = 7,
    ROC_LANG_INTERNAL_ERROR = 8,
    ROC_LANG_UNSUPPORTED = 9,
} roc_lang_status;

typedef struct roc_lang_session roc_lang_session;

uint32_t roc_lang_abi_version(void);
const uint8_t *roc_lang_compatibility_id(void);
size_t roc_lang_compatibility_id_len(void);

roc_lang_status roc_lang_session_new(const char *app_path, roc_lang_session **out_session);
void roc_lang_session_free(roc_lang_session *session);
roc_lang_status roc_lang_session_diagnostics(
    const roc_lang_session *session,
    const uint8_t **out_ptr,
    size_t *out_len);
uint32_t roc_lang_session_error_count(const roc_lang_session *session);
uint32_t roc_lang_session_warning_count(const roc_lang_session *session);

#ifdef __cplusplus
}
#endif

#endif
