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

typedef void (*roc_lang_hosted_fn)(void *arg0, void *arg1, void *arg2);

typedef struct roc_lang_hosted_functions {
    uint32_t count;
    roc_lang_hosted_fn *fns;
} roc_lang_hosted_functions;

/* Mirrors Roc's builtins.host_abi.RocOps layout. */
typedef struct roc_lang_roc_ops {
    void *env;
    void *(*roc_alloc)(struct roc_lang_roc_ops *ops, size_t length, size_t alignment);
    void (*roc_dealloc)(struct roc_lang_roc_ops *ops, void *ptr, size_t alignment);
    void *(*roc_realloc)(struct roc_lang_roc_ops *ops, void *ptr, size_t new_length, size_t alignment);
    void (*roc_dbg)(struct roc_lang_roc_ops *ops, const uint8_t *bytes, size_t len);
    void (*roc_expect_failed)(struct roc_lang_roc_ops *ops, const uint8_t *bytes, size_t len);
    void (*roc_crashed)(struct roc_lang_roc_ops *ops, const uint8_t *bytes, size_t len);
    roc_lang_hosted_functions hosted_fns;
} roc_lang_roc_ops;

uint32_t roc_lang_abi_version(void);
const uint8_t *roc_lang_compatibility_id(void);
size_t roc_lang_compatibility_id_len(void);
size_t roc_lang_roc_ops_size(void);

roc_lang_status roc_lang_session_new(const char *app_path, roc_lang_session **out_session);
void roc_lang_session_free(roc_lang_session *session);
roc_lang_status roc_lang_session_diagnostics(
    const roc_lang_session *session,
    const uint8_t **out_ptr,
    size_t *out_len);
uint32_t roc_lang_session_error_count(const roc_lang_session *session);
uint32_t roc_lang_session_warning_count(const roc_lang_session *session);

roc_lang_status roc_lang_session_prepare(roc_lang_session *session);
uint32_t roc_lang_session_entrypoint_count(const roc_lang_session *session);
roc_lang_status roc_lang_session_entrypoint_name(
    const roc_lang_session *session,
    uint32_t ordinal,
    const uint8_t **out_ptr,
    size_t *out_len);
roc_lang_status roc_lang_session_run(
    roc_lang_session *session,
    uint32_t ordinal,
    void *arg_ptr,
    void *ret_ptr,
    const roc_lang_roc_ops *ops);

#ifdef __cplusplus
}
#endif

#endif
